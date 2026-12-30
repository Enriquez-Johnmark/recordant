const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of a virus that became known after a file was stored (W16.8,
// D-257): the Document page and the Inbox say so and give the file to nobody,
// and all of it is as before once the scanner no longer finds it; on a desktop
// and a phone.
// Needs the web server on a fresh database with the demo seed and the storage
// server, as scripts/browser-flows.sh makes them.
// Usage: node tests/browser/viruses-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-viruses-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';

function base32Decode(s) {
  const alpha = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'; let bits = '';
  for (const c of s.replace(/=+$/, '')) bits += alpha.indexOf(c).toString(2).padStart(5, '0');
  const out = []; for (let i = 0; i + 8 <= bits.length; i += 8) out.push(parseInt(bits.slice(i, i + 8), 2));
  return Buffer.from(out);
}
function totp(secret, t = Date.now()) {
  const counter = Buffer.alloc(8); counter.writeBigUInt64BE(BigInt(Math.floor(t / 1000 / 30)));
  const h = crypto.createHmac('sha1', base32Decode(secret)).update(counter).digest();
  const o = h[h.length - 1] & 0xf;
  return String(((h.readUInt32BE(o) & 0x7fffffff) % 1e6)).padStart(6, '0');
}
function check(ok, what) { if (!ok) throw new Error(`failed: ${what}`); console.log(`ok: ${what}`); }
function sql(query) { return execFileSync('psql', [db, '-At', '-c', query]).toString().trim(); }
(async () => {
  const company = sql(`SELECT company_id FROM memberships m JOIN users u ON u.id = m.user_id WHERE u.email = 'demo@acme.test'`);
  const demo = sql(`SELECT id FROM users WHERE email = 'demo@acme.test'`);
  const id = (kind, n) => `01KC0000000000000000${kind}${String(n).padStart(4, '0')}`;
  const [document, waiting] = [id('DC', 1), id('DC', 2)];
  sql(`INSERT INTO documents (company_id, id, title, status, folder_id, document_type_id, created_by, filed_by, filed_at)
       SELECT '${company}', '${document}', 'Price list of a supplier', 'filed', f.id, t.id, ${demo}, ${demo}, now()
       FROM folders f, document_types t WHERE f.company_id = '${company}' AND t.company_id = '${company}' AND t.name LIKE 'Contract%' LIMIT 1`);
  sql(`INSERT INTO documents (company_id, id, title, status, created_by) VALUES ('${company}', '${waiting}', 'prices-2.docx', 'inbox', ${demo})`);
  const folder = sql(`SELECT storage_folder FROM companies WHERE id = '${company}'`);
  const word = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';
  for (const [n, of] of [[1, document], [2, waiting]]) {
    sql(`BEGIN; INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
         VALUES ('${company}', '${id('VR', n)}', '${folder}/prices-${n}', repeat('${n}', 64), 48123, '${word}', 'prices-${n}.docx');
         INSERT INTO versions (company_id, id, document_id, created_by) VALUES ('${company}', '${id('VR', n)}', '${of}', ${demo}); COMMIT`);
  }
  sql(`INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id, sha256)
       VALUES ('${company}', '${id('VQ', 2)}', ${demo}, 'prices-2.docx', '${word}', 48123, '${folder}/q-2', 'gone', 'clean', '${waiting}', repeat('2', 64))`);
  sql(`UPDATE version_states SET state = 'official' WHERE version_id = '${id('VR', 1)}'`);

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  const context = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale, acceptDownloads: true });
  const p = await context.newPage();
  p.on('pageerror', e => errs.push(e.message));
  p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
  await p.goto(`${base}/login`);
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', password);
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox');
  const shot = (name) => pictured(p, `${dir}/${name}.png`);
  const download = p.getByRole('link', { name: 'Download, v1' });
  const pack = p.getByRole('button', { name: 'Evidence pack, v1' });
  await p.goto(`${base}/documents/${document}`);
  await download.waitFor(); await pack.waitFor();

  // Found the night after.
  sql(`INSERT INTO virus_checks (company_id, version_id, checked_at, virus, found_at)
       SELECT company_id, version_id, now(), 'Doc.Trojan.New-1', now() FROM original_files WHERE version_id IN ('${id('VR', 1)}', '${id('VR', 2)}')`);
  await p.reload();
  await p.getByText('A virus was found in this file (Doc.Trojan.New-1), so nobody can download it.').waitFor();
  await p.getByText('A virus was found in this file, so it isn’t shown.').waitFor();
  check(await download.count() === 0 && await pack.count() === 0, 'nobody gets the file, nor an evidence pack of it');
  await shot('1-document');
  await p.goto(`${base}/inbox?item=${waiting}`);
  await p.getByText('Virus found').waitFor();
  await p.getByText('A virus was found in it since.').waitFor();
  check(await p.getByText('Checked', { exact: true }).count() === 0, 'nothing beside it says that it passed');
  await shot('2-inbox');
  await p.setViewportSize({ width: 390, height: 844 });
  await p.goto(`${base}/documents/${document}`);
  await p.getByText('A virus was found in this file (Doc').waitFor();
  await noScroll(p, 'the Document page on a phone');
  await shot('3-phone');

  // The scanner was wrong.
  sql(`UPDATE virus_checks SET virus = NULL, found_at = NULL`);
  await p.reload();
  await download.waitFor();
  check(await p.getByText('A virus was found').count() === 0, 'it can be downloaded again');
  if (errs.length) throw new Error(`errors on the page: ${errs.join('; ')}`);
  await b.close();
})().catch((error) => { console.error(error); process.exit(1); });
