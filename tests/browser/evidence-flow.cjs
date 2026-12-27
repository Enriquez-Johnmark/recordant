const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the evidence pack (W11.5, D-214): an admin opens it on the
// Document page, types their password and saves one ZIP file with the file of
// the Version in it, whose fingerprint is the one it states; and the Activity
// log says so; on a desktop and a phone.
// Needs the web server on a fresh database with the demo seed and the storage
// server, as scripts/browser-flows.sh makes them.
// Usage: node tests/browser/evidence-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-evidence-'));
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
  const key = `${sql(`SELECT storage_folder FROM companies WHERE id = '${company}'`)}/lease-1`;
  const lease = Buffer.from('%PDF-1.7 the lease of the Makati office');
  const sha256 = crypto.createHash('sha256').update(lease).digest('hex');
  execFileSync('python3', ['-c', `
import boto3, sys
boto3.client("s3", endpoint_url="http://127.0.0.1:9000", region_name="us-east-1", aws_access_key_id="dev-worker-originals", aws_secret_access_key="dev-worker-originals").put_object(
    Bucket="recordant-originals", Key=sys.argv[1], Body=sys.stdin.buffer.read())`, key], { input: lease });
  sql(`BEGIN; INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename, digitally_signed)
       VALUES ('${company}', '${id('VR', 1)}', '${key}', '${sha256}', ${lease.length}, 'application/pdf', 'lease, signed.pdf', false);
       INSERT INTO versions (company_id, id, document_id, created_by) VALUES ('${company}', '${id('VR', 1)}', '${document}', ${demo}); COMMIT`);
  sql(`INSERT INTO fixity_checks (company_id, version_id, checked_at, outcome) VALUES ('${company}', '${id('VR', 1)}', now(), 'sound')`);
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
  const button = p.getByRole('button', { name: 'Evidence pack, v1' });
  await button.click();
  await p.getByRole('heading', { name: 'Evidence pack of v1' }).waitFor();
  await shot('1-open');

  // As if the password was typed a while ago.
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await p.getByRole('button', { name: 'Download evidence pack' }).click();
  await p.locator('#reentry-password').waitFor();
  await shot('2-password');
  await p.fill('#reentry-password', password);
  const [file] = await Promise.all([p.waitForEvent('download'), p.keyboard.press('Enter')]);
  check(file.suggestedFilename() === 'Lease of the Makati office, signed copy v1 evidence pack.zip', `it is called ${file.suggestedFilename()}`);
  const kept = path.join(dir, 'pack.zip');
  await file.saveAs(kept);
  const said = JSON.parse(execFileSync('python3', ['-I', '-c', `
import hashlib, json, sys, zipfile
z = zipfile.ZipFile(sys.argv[1])
assert z.testzip() is None
print(json.dumps([z.namelist(), hashlib.sha256(z.read("original/lease, signed.pdf")).hexdigest(), z.read("about.txt").decode()]))`, kept]).toString());
  check(said[0].length === 8 && said[1] === sha256 && said[2].includes(sha256), 'it holds the file, with its own fingerprint');
  fs.unlinkSync(kept);
  check(await p.getByRole('heading', { name: 'Evidence pack of v1' }).count() === 0, 'and the page is as it was');
  await p.reload();
  await p.getByText('made the evidence pack of v1').first().waitFor();
  check(true, 'the Activity log says so');

  await p.setViewportSize({ width: 390, height: 844 });
  await button.click();
  await p.getByRole('heading', { name: 'Evidence pack of v1' }).waitFor();
  await noScroll(p, 'the Document page on a phone');
  await shot('3-phone');

  check(errs.length === 0, `no error in the browser's console ${errs.join('; ')}`);
  await b.close();
})().catch((e) => { console.error(e); process.exit(1); });
