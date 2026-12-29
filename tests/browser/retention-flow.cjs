const { launch, settle, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of retention (W11.1, D-236): Demo says how long contracts
// are kept, finds which are past it and which lack the day it counts from,
// keeps one longer from the list and from its page, and is told in Trash
// what goes before its time. Jose, who is no admin, sees only until when.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/retention-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-retention-'));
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
  sql(`UPDATE documents SET expiry_date = '2011-05-31' WHERE id = '${lease}'`);
  sql(`UPDATE documents SET expiry_date = '2099-05-31' WHERE id = '${permit}'`);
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
  const type = sql(`SELECT id FROM document_types WHERE company_id = '${company}' AND preset_key = 'contract'`);
  const source = 'Letter of our tax adviser of March 3, 2026';

  const demo = await signIn('demo@acme.test');
  await demo.goto(`${base}/trash`);
  await demo.getByRole('link', { name: 'Retention', exact: true }).click();
  await demo.getByText('No Document type has a retention rule yet.').waitFor();
  check(true, 'we have no rule of our own');

  // The rule of a type.
  await demo.goto(`${base}/document-types?type=${type}`);
  const section = demo.getByRole('region', { name: 'Retention', exact: true });
  await section.getByText('Recordant suggests no period yet.').waitFor();
  await section.getByRole('button', { name: 'Set retention' }).click();
  await demo.getByRole('button', { name: 'Save retention' }).click();
  await demo.getByText('Enter whole years, from 1 to 100.').waitFor();
  check(await demo.getByLabel('Years to keep').evaluate(e => e === document.activeElement), 'a refused rule goes to what is wrong');
  await demo.getByLabel('Years to keep').fill('10');
  await choose(demo, demo.getByLabel('Counted from'), 'Expiry date');
  await demo.getByLabel('What requires it').fill(source);
  await section.scrollIntoViewIfNeeded();
  await shot(demo, 'rule-form');
  await phone(demo); await noScroll(demo, 'the rule form'); await shot(demo, 'rule-form-phone'); await wide(demo);
  await demo.getByRole('button', { name: 'Save retention' }).click();
  await section.getByText('10 years from its expiry date').waitFor();
  check(true, 'the type says how long its Documents are kept');
  await shot(demo, 'rule');
  await section.getByRole('button', { name: 'Edit retention' }).click();
  await choose(demo, demo.getByLabel('Counted from'), 'The day its Project closed');
  await demo.getByText('Every Project a Document is linked to').waitFor();
  await section.getByRole('button', { name: 'Cancel' }).click();

  // What is past it, and what lacks the day.
  await demo.goto(`${base}/retention`);
  const list = demo.getByRole('list', { name: 'Past retention' });
  await list.getByRole('link', { name: 'Lease contract, Unit 3B' }).waitFor();
  check(await list.getByRole('listitem').count() === 1, 'only what is over is listed');
  await list.getByText('Kept 10 years from its expiry date, May 31, 2011.').waitFor();
  await shot(demo, 'past');
  await phone(demo); await noScroll(demo, 'the list'); await shot(demo, 'past-phone'); await wide(demo);
  await demo.getByRole('link', { name: 'No day to count from' }).click();
  await demo.getByRole('link', { name: 'Demand letter to Ana Cruz' }).waitFor();
  await demo.getByText('Its expiry date is not filled in.').waitFor();
  await shot(demo, 'no-day');
  check(true, 'what lacks the day is listed apart');

  // One is kept longer.
  await demo.goto(`${base}/retention`);
  await demo.getByRole('button', { name: 'Keep longer: Lease contract, Unit 3B' }).click();
  await demo.getByLabel('Keep until').fill('2020-01-01');
  await demo.getByLabel('Reason').fill('The case about the deposit is not over');
  await demo.getByRole('button', { name: 'Keep longer', exact: true }).click();
  await demo.getByText('Choose a day after today.').waitFor();
  await demo.getByLabel('Keep until').fill('2090-06-30');
  await shot(demo, 'keep-longer');
  await demo.getByRole('button', { name: 'Keep longer', exact: true }).click();
  await demo.getByText('Nothing you manage is past its retention.').waitFor();
  check(true, 'one that is kept longer leaves the list');

  await demo.goto(`${base}/documents/${lease}`);
  const panel = demo.getByRole('region', { name: 'Retention', exact: true });
  await panel.getByText('Kept until Jun 30, 2090.').waitFor();
  await panel.getByText('The case about the deposit is not over').waitFor();
  await panel.scrollIntoViewIfNeeded();
  await shot(demo, 'document');
  await panel.getByRole('button', { name: 'Change the day' }).click();
  await demo.getByLabel('Keep until').fill('2050-06-30');
  await phone(demo); await noScroll(demo, 'the panel'); await shot(demo, 'document-phone'); await wide(demo);
  await demo.getByRole('button', { name: 'Keep longer', exact: true }).click();
  await panel.getByText('Kept until Jun 30, 2050.').waitFor();
  check(true, 'the day can be changed');

  // Someone else reads until when, and cannot change it.
  const jose = await signIn('jose@acme.test');
  await jose.goto(`${base}/documents/${lease}`);
  const his = jose.getByRole('region', { name: 'Retention', exact: true });
  await his.getByText('Kept until Jun 30, 2050.').waitFor();
  check(await his.getByRole('button').count() === 0, 'someone who is no admin reads it and changes nothing');
  await jose.goto(`${base}/trash`);
  await jose.getByRole('button', { name: /^Restore/ }).first().waitFor();
  check(await jose.getByRole('link', { name: 'Retention', exact: true }).count() === 0, 'nor has the list');

  await panel.getByRole('button', { name: 'Keep as usual' }).click();
  await panel.getByText('That day has passed.').waitFor();
  check(true, 'and it is taken back');

  // Trash says what goes before its time.
  await demo.goto(`${base}/trash`);
  await demo.getByRole('button', { name: 'Delete permanently: Mayor’s permit 2025' }).click();
  await demo.getByText('Its retention is not over: it is to be kept until May 31, 2109.').waitFor();
  await settle(demo);
  await shot(demo, 'too-soon');
  check(true, 'Trash says that its time is not over');

  check(errs.length === 0, `no page errors: ${errs.join('; ')}`);
  await b.close();
})().catch(e => { console.error(e.message); process.exit(1); });
