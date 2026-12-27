const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of a company's own export (W9.6, D-212): an admin asks for
// it, with their password, sees it being made and ready, and downloads it;
// how a failed, withdrawn and old one read; on a desktop and a phone.
// Needs the web server on a fresh database with the demo seed and one staff
// account, as scripts/browser-flows.sh makes them.
// Usage: node tests/browser/export-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-export-'));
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
/** The export queue's own worker, until nothing waits. */
function makeExports() { execFileSync('./target/debug/recordant', ['queue:work', '--queue=export', '--stop-when-empty'], { stdio: 'pipe' }); }

(async () => {
  const company = sql(`SELECT company_id FROM memberships m JOIN users u ON u.id = m.user_id WHERE u.email = 'demo@acme.test'`);
  const demo = sql(`SELECT id FROM users WHERE email = 'demo@acme.test'`);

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
  const heading = p.getByRole('heading', { name: 'Export every record' });
  await p.getByRole('link', { name: 'Company settings' }).click(); await p.waitForURL('**/company-settings');
  await p.getByRole('link', { name: 'Export', exact: true }).click(); await p.waitForURL('**/company-export'); await heading.waitFor();
  check(await p.getByRole('link', { name: 'Company settings' }).getAttribute('aria-current') === 'page', 'the menu shows where this is');
  check(await p.getByText('Nobody has made one here yet.').isVisible(), 'there is none yet');
  await shot('1-none');

  // As if the password was typed a while ago.
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await p.getByRole('button', { name: 'Make an export' }).click();
  await p.locator('#reentry-password').waitFor();
  await shot('2-password');
  await p.fill('#reentry-password', password); await p.keyboard.press('Enter');
  await p.getByText('It will start soon.').waitFor();
  check(await p.getByRole('button', { name: 'Making the export…' }).isDisabled(), 'one at a time');
  await shot('3-waiting');

  makeExports();
  await p.getByRole('button', { name: 'Download' }).waitFor({ timeout: 15000 });
  check(await p.getByText(/You can download it until/).isVisible(), 'the page finds out by itself, and says until when');
  await shot('4-ready');
  await p.getByRole('button', { name: 'Make an export' }).click();
  await p.getByRole('alert').getByText('You made an export less than a day ago.').waitFor();
  await shot('5-one-a-day');

  const arriving = p.waitForEvent('download');
  await p.getByRole('button', { name: 'Download' }).click();
  const file = await arriving;
  check(/ export \d{4}-\d\d-\d\d\.zip$/.test(file.suggestedFilename()), `it is called ${file.suggestedFilename()}`);
  const kept = path.join(dir, 'export.zip');
  await file.saveAs(kept);
  const names = execFileSync('python3', ['-I', '-c', 'import sys, zipfile; z = zipfile.ZipFile(sys.argv[1]); assert z.testzip() is None; print("\\n".join(z.namelist()))', kept]).toString().split('\n');
  check(['README.txt', 'manifest.json', 'SHA256SUMS', 'lists/documents.csv'].every((name) => names.includes(name)), 'it is a whole ZIP file with the lists in it');
  fs.unlinkSync(kept);

  await p.goto(`${base}/activity`);
  for (const sentence of ['asked for an export of every record of the company', 'downloaded the export of every record of the company']) {
    check(await p.getByText(sentence).count() > 0, `Activity says “${sentence}”`);
  }

  // The others, and how long names and lists fit.
  sql(`INSERT INTO company_exports (company_id, id, asked_by, asked_at, state, storage_key, size_bytes, documents, files, problems, until)
       SELECT c.id, new_ulid(), ${demo}, now() - d * interval '1 day', s, CASE WHEN s = 'ready' THEN c.storage_folder || '/x' END,
              CASE WHEN s = 'ready' THEN 48318382080 END, 120000, 131072, p, now() + (7 - d) * interval '1 day'
       FROM companies c, (VALUES (3, 'withdrawn', 0), (4, 'failed', 0), (5, 'ready', 2), (12, 'ready', 0)) v (d, s, p) WHERE c.id = '${company}'`);
  await p.goto(`${base}/company-export`); await heading.waitFor();
  check(await p.getByRole('button', { name: 'Download' }).count() === 2, 'only those that are there can be downloaded');
  check(await p.getByText('Something in it was erased afterwards').isVisible(), 'a withdrawn one says why');
  check(await p.getByText(/GB. It can no longer be downloaded/).isVisible(), 'an old one says it is over');
  await shot('6-every-kind');
  await p.setViewportSize({ width: 390, height: 844 });
  await noScroll(p, 'the Export page on a phone');
  await shot('7-phone');

  check(errs.length === 0, `no errors in the console ${errs.join('; ')}`);
  await b.close();
})().catch((e) => { console.error(e); process.exit(1); });
