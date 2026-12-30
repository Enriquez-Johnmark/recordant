const { launch, settle, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of legal holds (W11.2, D-235): Demo puts a Folder on hold,
// finds that nothing in it can be deleted for good, puts another Document and
// a Contact on the same hold, and releases it with his password. Jose, who
// manages the Folder, is told nothing of it.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/legal-holds-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-holds-'));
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
const leases = '01KC00000000000000000FDH01';
const lease = '01KC00000000000000000DCH01';
const permit = '01KC00000000000000000DCH02';
const letter = '01KC00000000000000000DCH03';

(async () => {
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Jose Reyes', 'jose@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id) SELECT '${company}', u.id, r.id
       FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Staff' WHERE u.email = 'jose@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO folders (company_id, id, name) VALUES ('${company}', '${leases}', 'Leases and disputes with the tenants of the Quezon City building')`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
       SELECT '${company}', '01KC00000000000000000GRH01', '${leases}', id, 'manage' FROM users WHERE email = 'jose@acme.test'`);
  sql(`INSERT INTO contacts (company_id, id, name, kind, created_by)
       SELECT '${company}', '01KC00000000000000000CTH01', 'Santos Hardware', 'organisation', id FROM users WHERE email = 'demo@acme.test'`);
  const general = sql(`SELECT id FROM folders WHERE company_id = '${company}' AND name = 'General'`);
  for (const [id, title, folder] of [[lease, 'Lease contract, Unit 3B', leases], [permit, 'Mayor’s permit 2025', leases], [letter, 'Demand letter to Ana Cruz', general]]) {
    const version = `${id.slice(0, 21)}VR${id.slice(-3)}`;
    sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
         SELECT '${company}', '${id}', '${title}', u.id, 'filed', '${folder}', now(), t.id
         FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract' WHERE u.email = 'demo@acme.test'`);
    sql(`BEGIN;
         INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
           VALUES ('${company}', '${version}', (SELECT storage_folder || '/hold-${version}' FROM companies WHERE id = '${company}'), repeat('a', 64), 10, 'application/pdf', 'scan.pdf');
         INSERT INTO versions (company_id, id, document_id, created_by)
           SELECT '${company}', '${version}', '${id}', id FROM users WHERE email = 'demo@acme.test';
         COMMIT`);
  }
  sql(`UPDATE documents SET trashed_at = now(), trashed_by = (SELECT id FROM users WHERE email = 'jose@acme.test') WHERE id = '${permit}'`);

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
  const choose = async (p, field, option) => {
    await field.click(); await p.getByRole('option', { name: option }).click();
    await p.getByRole('listbox').waitFor({ state: 'hidden' });
  };

  // 1. Demo finds the page and puts the Folder on hold.
  const demo = await signIn('demo@acme.test');
  await demo.goto(`${base}/company-settings`);
  await demo.getByRole('link', { name: 'Legal holds' }).click(); await demo.waitForURL('**/legal-holds');
  check(await demo.getByText(/^There is no legal hold/).isVisible(), 'there is none at first');
  await shot(demo, '01-none');
  await demo.getByRole('button', { name: 'Place a hold' }).click();
  const form = demo.getByRole('region', { name: 'Place a legal hold' });
  check(await demo.locator('#hold-name').evaluate(field => field === document.activeElement), 'the form starts at its first field');
  await form.getByRole('button', { name: 'Place the hold' }).click();
  await form.getByText('Give the hold a name, such as the case it is for.').waitFor();
  check(await form.getByText('Choose what to put on hold.').isVisible(), 'each thing that is missing is said');
  await shot(demo, '02-missing');
  await form.getByLabel('Name', { exact: true }).fill('Cruz against Acme, Civil Case 24-1187');
  await form.getByLabel('Reason').fill('Ana Cruz sued us over the lease of Unit 3B.');
  await choose(demo, form.getByLabel('Folder', { exact: true }), /^Leases and disputes/);
  await shot(demo, '03-form');
  await phone(demo); await noScroll(demo, 'the form'); await shot(demo, '04-form-phone'); await wide(demo);
  await form.getByRole('button', { name: 'Place the hold' }).click();
  await demo.getByText('Hold placed. Nothing on it can be deleted until an admin releases it.').waitFor();
  await demo.getByText('In force', { exact: true }).waitFor();
  check(await demo.getByText(/You can open 1 of the Documents on it now\.$/).isVisible(), 'the page counts what he can open');
  await shot(demo, '05-placed');
  await phone(demo); await noScroll(demo, 'the list of holds'); await shot(demo, '06-placed-phone'); await wide(demo);

  // 2. What is in Trash can’t be deleted, and Jose reads no reason why.
  await demo.goto(`${base}/trash`);
  await demo.getByRole('table').getByText(/^On legal hold for “Cruz against Acme/).waitFor();
  check(await demo.getByRole('button', { name: /^Delete permanently/ }).count() === 0, 'Trash offers no deleting for good');
  check(await demo.getByRole('button', { name: /^Restore/ }).count() === 1, 'and still brings it back');
  await shot(demo, '07-trash');
  await phone(demo); await noScroll(demo, 'Trash'); await shot(demo, '08-trash-phone'); await wide(demo);
  const jose = await signIn('jose@acme.test');
  await jose.goto(`${base}/trash`);
  await jose.getByRole('table').getByText('Mayor’s permit 2025').waitFor();
  check(await jose.getByText(/hold/i).count() === 0, 'Jose is told of no hold in Trash');
  await jose.goto(`${base}/documents/${lease}`);
  await jose.getByRole('heading', { name: 'Lease contract, Unit 3B' }).waitFor();
  check(await jose.getByText(/legal hold/i).count() === 0, 'nor on a Document’s page');
  check((await jose.goto(`${base}/legal-holds`)).status() === 403, 'and the page is not his');

  // 3. Another Document goes on the same hold from its own page.
  await demo.goto(`${base}/documents/${lease}`);
  const panel = demo.getByRole('region', { name: 'Legal hold' });
  check(await panel.getByText(/^On hold for “Cruz against Acme, Civil Case 24-1187”\. It can’t be deleted for good/).isVisible(), 'the Document’s page says that it is on hold');
  await panel.scrollIntoViewIfNeeded(); await shot(demo, '09-document');
  await demo.goto(`${base}/documents/${letter}`);
  await panel.getByText('On none. Only admins see this.').waitFor();
  await choose(demo, panel.getByLabel('Put it on a hold'), /^Cruz against/);
  await panel.scrollIntoViewIfNeeded(); await shot(demo, '10-put-on');
  await reach(demo, panel.getByRole('button', { name: 'Put on hold' }), 'the button to put it on hold');
  await demo.keyboard.press('Enter');
  await panel.getByText(/^On hold for/).waitFor();
  await phone(demo); await noScroll(demo, 'the Document page'); await panel.scrollIntoViewIfNeeded(); await shot(demo, '11-put-on-phone'); await wide(demo);
  await panel.getByRole('link', { name: 'Place a new hold on it' }).click(); await demo.waitForURL('**/legal-holds?document=*');
  await form.getByText('Demand letter to Ana Cruz').waitFor();
  await shot(demo, '12-new-on-a-document');
  await form.getByRole('button', { name: 'Cancel' }).click();

  // 4. And all that is linked to a Contact.
  await demo.getByRole('button', { name: /^Put more on it: Cruz/ }).click();
  const more = demo.getByRole('region', { name: 'Put more on this hold' });
  await choose(demo, more.getByLabel('What to keep'), 'All of one Contact');
  await more.getByLabel('Contact', { exact: true }).pressSequentially('Santos', { delay: 20 });
  await demo.waitForFunction(() => document.querySelectorAll('datalist option').length === 1);
  await more.getByLabel('Contact', { exact: true }).fill('Santos Hardware');
  await shot(demo, '13-more');
  await more.getByRole('button', { name: 'Put on hold' }).click();
  await demo.getByText('Every Document linked to Santos Hardware').waitFor();
  check(sql(`SELECT count(*) FROM hold_items WHERE company_id = '${company}'`) === '3', 'three things are on it');
  await shot(demo, '14-three');

  // 5. Released with the password; then the permit can go.
  await demo.getByRole('button', { name: /^Release: Cruz/ }).click();
  const release = demo.getByRole('region', { name: /^Release “Cruz/ });
  await release.getByLabel('Reason').fill('Settled on December 20.');
  await shot(demo, '15-release');
  await phone(demo); await noScroll(demo, 'releasing'); await shot(demo, '16-release-phone'); await wide(demo);
  // Age the session's re-entry as ten minutes passing would.
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await release.getByRole('button', { name: 'Release the hold' }).click();
  await demo.locator('#reentry-password').waitFor(); await demo.fill('#reentry-password', password); await demo.keyboard.press('Enter');
  await demo.getByText('Hold released.').waitFor();
  await demo.getByText('Why it was released: Settled on December 20.').waitFor();
  check(await demo.getByRole('button', { name: /^Release:/ }).count() === 0, 'a released hold can’t be changed');
  await settle(demo); await shot(demo, '17-released');
  await demo.goto(`${base}/trash`);
  check(await demo.getByRole('button', { name: /^Delete permanently/ }).isVisible(), 'the permit can be deleted again');
  await demo.goto(`${base}/activity`);
  await demo.getByText(/released the legal hold “Cruz against Acme/).locator('visible=true').first().waitFor();
  await shot(demo, '18-log');

  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
