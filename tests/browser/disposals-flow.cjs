const { launch, settle, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of disposals (W11.3, D-237): Demo chooses what is past its
// retention, takes one out again, and cannot approve it; Ana, another admin,
// approves it with her password, and both read and download the certificate.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/disposals-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-disposals-'));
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

const company = '01KC0000000000000000DEM001';
const leases = '01KC00000000000000000FDP01';
const titles = ['Lease contract, Unit 3B', 'Lease contract, Unit 4, with the parking slots behind the Quezon City building', 'Demand letter to Ana Cruz', 'Contract with the old guard agency'];
const ids = titles.map((_, n) => `01KC00000000000000000DCP0${n + 1}`);

(async () => {
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Ana Lim', 'ana@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id) SELECT '${company}', u.id, r.id
       FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Admin' WHERE u.email = 'ana@acme.test' ON CONFLICT DO NOTHING`);
  sql(`UPDATE document_types SET keep_years = 10, keep_from = 'expiry_date', keep_source = 'Letter of our tax adviser of March 3, 2026'
       WHERE company_id = '${company}' AND preset_key = 'contract'`);
  sql(`INSERT INTO folders (company_id, id, name) VALUES ('${company}', '${leases}', 'Leases and disputes with the tenants')`);
  for (const [n, id] of ids.entries()) {
    const version = `${id.slice(0, 21)}VR${id.slice(-3)}`;
    sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id, expiry_date)
         SELECT '${company}', '${id}', '${titles[n]}', u.id, 'filed', '${leases}', now(), t.id, '201${n}-05-31'
         FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract' WHERE u.email = 'demo@acme.test'`);
    sql(`BEGIN;
         INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
           VALUES ('${company}', '${version}', (SELECT storage_folder || '/gone-${version}' FROM companies WHERE id = '${company}'), repeat('a', 64), 10, 'application/pdf', 'scan.pdf');
         INSERT INTO versions (company_id, id, document_id, created_by)
           SELECT '${company}', '${version}', '${id}', id FROM users WHERE email = 'demo@acme.test';
         COMMIT`);
  }

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function signIn(email) {
    const context = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
    const p = await context.newPage();
    p.on('pageerror', e => errs.push(e.message));
    await p.goto(`${base}/login`);
    await p.fill('#email', email); await p.fill('#password', password);
    await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
    await withTheApp(p);
    await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
    await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
    await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
    return p;
  }
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);
  const wide = p => p.setViewportSize({ width: 1440, height: 900 });
  const phone = p => p.setViewportSize({ width: 390, height: 844 });
  const there = () => sql(`SELECT count(*) FROM documents WHERE id IN ('${ids.join("','")}')`);

  // One admin prepares it from the list of what is past its retention.
  const demo = await signIn('demo@acme.test');
  await demo.goto(`${base}/trash`);
  await demo.getByRole('link', { name: 'Disposals', exact: true }).click();
  await demo.getByText('Nothing has been disposed of yet.').waitFor();
  await demo.getByRole('link', { name: 'Retention', exact: true }).last().click();
  await demo.getByRole('list', { name: 'Past retention' }).waitFor();
  await demo.getByRole('button', { name: 'Prepare all of them' }).waitFor();
  for (const title of titles.slice(0, 3)) await demo.getByLabel(`Choose ${title}`).check();
  await demo.getByText('3 Documents chosen').waitFor();
  await shot(demo, 'choosing');
  await phone(demo); await noScroll(demo, 'choosing'); await shot(demo, 'choosing-phone'); await wide(demo);
  await demo.getByRole('button', { name: 'Prepare disposal' }).click();
  await demo.getByRole('heading', { name: 'Disposal that waits' }).waitFor();
  await demo.getByText('Another admin has to approve it: Ana Lim.').waitFor();
  check(await demo.getByRole('button', { name: 'Approve and delete' }).count() === 0, 'whoever prepared it does not approve it');
  await shot(demo, 'prepared');
  await demo.getByRole('button', { name: `Take out: ${titles[2]}` }).click();
  await demo.getByText('Taken out. It stays as it is.').waitFor();
  await demo.getByRole('heading', { name: '2 Documents' }).waitFor();
  check(there() === '4', 'nothing is deleted yet');

  // Another approves it, with the password.
  const ana = await signIn('ana@acme.test');
  await ana.goto(`${base}/disposals`);
  await ana.getByRole('list', { name: 'Waiting for approval' }).getByRole('link').click();
  await ana.getByRole('button', { name: 'Approve and delete' }).waitFor();
  await phone(ana); await noScroll(ana, 'one that waits'); await shot(ana, 'waiting-phone'); await wide(ana);
  // As if she had signed in an hour ago.
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await ana.getByRole('button', { name: 'Approve and delete' }).click();
  await ana.getByText('Delete 2 Documents for good?').waitFor();
  await settle(ana);
  await shot(ana, 'approve');
  await ana.getByRole('button', { name: 'Delete for good' }).click();
  await ana.locator('#reentry-password').fill(password);
  await ana.locator('#reentry-password').press('Enter');
  await ana.getByRole('heading', { name: 'Certificate of disposal' }).waitFor();
  await ana.getByText('2 Documents deleted for good.').waitFor();
  check(there() === '2', 'what was approved is gone, and nothing else');
  await ana.getByText('One admin prepared it and another approved it.').waitFor();
  await settle(ana);
  await shot(ana, 'certificate');
  await phone(ana); await noScroll(ana, 'the certificate'); await shot(ana, 'certificate-phone'); await wide(ana);
  const [file] = await Promise.all([ana.waitForEvent('download'), ana.getByRole('link', { name: 'Download certificate' }).click()]);
  const text = fs.readFileSync(await file.path(), 'utf8');
  check(text.includes(titles[1]) && text.includes('Ana Lim') && !text.includes(titles[2]), `the certificate names what went: ${file.suggestedFilename()}`);

  await demo.goto(`${base}/disposals`);
  await demo.getByRole('list', { name: 'Done' }).getByRole('link', { name: /^2 Documents/ }).waitFor();
  await shot(demo, 'list');
  await phone(demo); await noScroll(demo, 'the list'); await shot(demo, 'list-phone'); await wide(demo);

  // One that is not wanted is cancelled.
  await demo.goto(`${base}/retention`);
  await demo.getByRole('button', { name: 'Prepare all of them' }).click();
  await demo.getByRole('button', { name: 'Cancel disposal' }).click();
  await demo.getByText('Disposal cancelled. Its Documents stay as they are.').waitFor();
  await demo.getByText('None is waiting.').waitFor();
  check(there() === '2', 'a cancelled one deletes nothing');

  check(errs.length === 0, `no page errors: ${errs.join('; ')}`);
  await b.close();
})().catch(e => { console.error(e.message); process.exit(1); });
