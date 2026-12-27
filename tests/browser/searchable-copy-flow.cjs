const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the searchable copy of a scan (W9.5, D-213): someone who
// may download asks for it on the Document page, sees that it is being made
// and then that it is ready, without loading the page again, and downloads
// it; how one that failed reads; on a desktop and a phone. The scan, its text
// and the file of the copy are put there by hand: the worker that makes one
// needs our containers, and tests/searchable_copies.rs runs it.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes them.
// Usage: node tests/browser/searchable-copy-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-searchable-'));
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
  const document = id('DC', 1);
  sql(`INSERT INTO documents (company_id, id, title, status, folder_id, document_type_id, created_by, filed_by, filed_at)
       SELECT '${company}', '${document}', 'Lease of the Makati office, signed copy', 'filed', f.id, t.id, ${demo}, ${demo}, now()
       FROM folders f, document_types t WHERE f.company_id = '${company}' AND t.company_id = '${company}' AND t.name LIKE 'Contract%' LIMIT 1`);
  const folder = sql(`SELECT storage_folder FROM companies WHERE id = '${company}'`);
  for (const n of [1, 2]) {
    sql(`BEGIN; INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename, digitally_signed)
         VALUES ('${company}', '${id('VR', n)}', '${folder}/scan-${n}', md5('${n}') || md5('${n}'), 4812345, 'application/pdf', 'lease-scan-${n}.pdf', false);
         INSERT INTO versions (company_id, id, document_id, created_by) VALUES ('${company}', '${id('VR', n)}', '${document}', ${demo}); COMMIT`);
    sql(`INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ('${company}', '${id('VR', n)}', 'read', 1, 1)`);
    sql(`INSERT INTO page_texts (company_id, version_id, page, body, read_from, sure) VALUES ('${company}', '${id('VR', n)}', 1, 'Lease', 'picture', 97)`);
    sql(`INSERT INTO page_places (company_id, version_id, page, places) VALUES ('${company}', '${id('VR', n)}', 1, '[["Lease", 1000, 1000, 0, 2000, 200]]')`);
  }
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
  await p.goto(`${base}/documents/${document}`);
  const second = p.getByRole('listitem').filter({ has: p.getByRole('heading', { name: 'v2', exact: true }) });
  const ask = p.getByRole('button', { name: 'Make searchable copy, v2' });
  await ask.waitFor();
  await shot('1-none');

  await ask.focus(); await p.keyboard.press('Enter');
  await second.getByText('Making a searchable copy.').waitFor();
  check(await ask.count() === 0, 'it is asked for once');
  check(sql(`SELECT count(*) FROM jobs WHERE queue = 'read' AND payload::text LIKE '%${id('VR', 2)}%'`) === '1', 'the worker is told');
  await shot('2-making');

  // As the worker does when it has made one.
  const copy = '%PDF-1.7 the searchable copy';
  execFileSync('python3', ['-c', `
import boto3, sys
boto3.client("s3", endpoint_url="http://127.0.0.1:9000", region_name="us-east-1", aws_access_key_id="dev-worker-derived", aws_secret_access_key="dev-worker-derived").put_object(
    Bucket="recordant-derived", Key=sys.argv[1], Body=sys.argv[2].encode())`, `${folder}/copy-2`, copy]);
  sql(`INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
       VALUES ('${company}', '${id('DV', 2)}', '${id('VR', 2)}', 'searchable', '${folder}/copy-2', repeat('a', 64), ${copy.length}, 'application/pdf')`);
  sql(`UPDATE searchable_copies c SET state = 'ready', text_of = t.updated_at FROM version_texts t WHERE t.version_id = c.version_id`);
  const save = p.getByRole('link', { name: 'Download searchable copy, v2' });
  await save.waitFor({ timeout: 15000 });
  check(true, 'the page shows that it is ready by itself');
  await shot('3-ready');
  const [file] = await Promise.all([p.waitForEvent('download'), save.click()]);
  check(file.suggestedFilename() === 'lease-scan-2 (searchable).pdf', `its name: ${file.suggestedFilename()}`);
  check(fs.readFileSync(await file.path()).toString() === copy, 'the copy itself is saved');
  await p.reload();
  await p.getByText('downloaded the searchable copy of v2').first().waitFor();
  check(true, 'the Activity log says so');

  // The other could not be made.
  await p.getByRole('button', { name: 'Make searchable copy, v1' }).click();
  await p.getByText('Making a searchable copy.').waitFor();
  sql(`UPDATE searchable_copies SET state = 'failed' WHERE version_id = '${id('VR', 1)}'`);
  await p.getByRole('button', { name: 'Try again to make searchable copy, v1' }).waitFor({ timeout: 15000 });
  await shot('4-failed');
  await p.setViewportSize({ width: 390, height: 844 });
  await noScroll(p, 'the Document page on a phone');
  await shot('5-phone');
  if (errs.length) throw new Error(`errors on the page: ${errs.join('; ')}`);
  await b.close();
})().catch((error) => { console.error(error); process.exit(1); });
