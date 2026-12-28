const { launch, withTheApp, settle } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of Document types (W2.3, D-153): a company admin opens the
// page from the sidebar, adds a type with aliases, is told a name another
// type uses is taken, adds a text field and a choice field, moves a field,
// changes a choice's options, sets the type's sensitivity label, issue statuses
// and reminders (W2.6), retires a field, retires and restores the
// type, and deletes it once nothing uses it; a preset offers no Delete. The
// Folder a sensitivity label suggests is chosen and cleared, and what the
// type usually says is listed (W14.13). A
// Staff member has no link and gets a 403. The page is checked on a phone
// too.
// Needs the web server on a fresh database with the demo seed (README); the
// check adds a Staff colleague with `psql`.
// Usage: node tests/browser/document-types-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-types-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';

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

/** Sign in with the password and set up an authenticator (first sign-in). */
async function signIn(p, email) {
  await p.goto(`${base}/login`);
  await p.fill('#email', email); await p.fill('#password', password);
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  const secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
}

(async () => {
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Jose Reyes', 'jose@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'
       ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Staff'
       WHERE u.email = 'jose@acme.test' ON CONFLICT DO NOTHING`);

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function page() {
    const context = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
    const p = await context.newPage();
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
    return p;
  }
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);
  const status = p => p.locator('output').textContent();
  const list = p => p.getByRole('navigation', { name: 'Document types', exact: true });

  // 1. The admin opens the page from the sidebar: every preset, the first chosen.
  const p = await page();
  await signIn(p, 'demo@acme.test');
  await p.getByRole('link', { name: 'Document types' }).click();
  await p.waitForURL('**/document-types'); await settle(p);
  check(await list(p).getByRole('link').count() === 22, 'the 22 presets are listed');
  check(await p.locator('#type-title').textContent() === 'Bank Statement', 'the first type is open beside the list');
  check(await p.getByRole('button', { name: 'Delete', exact: true }).count() === 0, 'a preset offers no Delete');
  await shot(p, '01-page');

  // 2. A new type with aliases; a name another type uses is refused.
  await p.getByRole('button', { name: 'New type' }).click();
  await p.fill('#type-name', 'OR');
  await p.getByRole('button', { name: 'Create type' }).click();
  await p.getByText('Another Document type is already called “OR”.').waitFor();
  check(true, 'an alias of another type is refused as a name, with a message');
  await shot(p, '02-name-taken');
  await p.fill('#type-name', 'Delivery note'); await p.fill('#type-aliases', 'DN, Waybill');
  await p.getByRole('button', { name: 'Create type' }).click();
  await p.waitForURL(/type=/); await settle(p);
  check((await status(p)).includes('Document type “Delivery note” added.'), 'the type is added and chosen');
  check(await p.getByText('Also found as DN, Waybill').isVisible(), 'its aliases are shown');

  // 3. Two fields: a text field and a choice.
  await p.getByRole('button', { name: 'Add field' }).click();
  await p.fill('#field-label', 'Truck plate');
  await p.getByRole('button', { name: 'Add field' }).last().click(); await settle(p);
  await p.getByRole('button', { name: 'Add field' }).click();
  await p.fill('#field-label', 'Route');
  await p.click('#field-kind'); await p.getByRole('option', { name: 'Choice' }).click();
  await p.fill('#field-options', 'North\nSouth\n');
  await p.getByRole('button', { name: 'Add field' }).last().click(); await settle(p);
  const labels = async () => (await p.locator('ol > li span.font-medium').allTextContents());
  check(JSON.stringify(await labels()) === '["Truck plate","Route"]', 'both fields are listed in order');
  check(await p.getByText('Choice: North, South').isVisible(), 'the choice shows its options');
  await shot(p, '03-fields');

  // 4. Route moves up; its options change.
  await p.getByRole('button', { name: 'Move Route up' }).click(); await settle(p);
  check(JSON.stringify(await labels()) === '["Route","Truck plate"]', 'Route moved up');
  await p.getByRole('button', { name: 'Edit Route' }).click();
  await p.locator('textarea').fill('North\nSouth\nVisayas');
  await p.getByRole('button', { name: 'Save', exact: true }).click(); await settle(p);
  check(await p.getByText('Choice: North, South, Visayas').isVisible(), 'a choice was added');

  // 5. Truck plate is retired, in place.
  await p.getByRole('button', { name: 'Retire Truck plate' }).click();
  await p.getByRole('button', { name: 'Retire field' }).click(); await settle(p);
  check(await p.locator('ol > li', { hasText: 'Truck plate' }).getByText('Retired').isVisible(), 'the field is marked Retired');
  await shot(p, '04-field-retired');

  // 6. The type is retired, then restored.
  await p.getByRole('button', { name: 'Retire', exact: true }).click();
  await p.getByRole('button', { name: 'Retire type' }).click(); await settle(p);
  check(await list(p).getByRole('link', { name: /Delivery note/ }).count() === 0, 'a retired type leaves the list');
  check(await p.getByText('Retired (1)').isVisible(), 'and waits under Retired');
  await shot(p, '05-type-retired');
  await p.getByRole('button', { name: 'Restore', exact: true }).click();
  await p.getByRole('button', { name: 'Restore type' }).click(); await settle(p);
  check(await list(p).getByRole('link', { name: /Delivery note/ }).count() === 1, 'restored, it is listed again');

  // 6b. Its sensitivity label, issue statuses and reminders (W2.6, D-157).
  await p.getByRole('button', { name: 'Edit', exact: true }).click();
  await p.click('#type-sensitivity'); await p.getByRole('option', { name: 'Internal' }).click();
  await p.getByRole('button', { name: 'Use the common ones' }).click();
  check(await p.inputValue('#type-statuses') === 'For Information\nFor Approval\nFor Construction\nAs-Built', 'the common issue statuses are filled in');
  await p.check('#type-on-paper'); await p.check('#type-expires');
  await shot(p, '05b-type-settings');
  await p.getByRole('button', { name: 'Save', exact: true }).click(); await settle(p);
  for (const line of ['Labelled Internal unless the person filing chooses otherwise.', 'Issue statuses: For Information, For Approval, For Construction, As-Built.', 'Usually kept on paper.', 'Usually has an expiry date.']) {
    check(await p.getByText(line).isVisible(), line);
  }
  await p.click('#suggested-internal'); await p.getByRole('option', { name: 'General' }).click(); await settle(p);
  check((await status(p)).includes('Suggested Folder saved.') && (await p.locator('#suggested-internal').textContent()) === 'General', 'Internal suggests General');
  await shot(p, '05c-suggested-folders');
  await p.click('#suggested-internal'); await p.getByRole('option', { name: 'No suggestion' }).click(); await settle(p);
  check(await p.locator('#suggested-internal').textContent() === 'No suggestion', 'and then nothing again');

  // 6c. What it usually says of a Contact or a Project (W14.13, D-224).
  const usual = p.getByRole('region', { name: 'Usual Facts' });
  const addUsual = async (name, kind, more = async () => {}) => {
    await usual.getByRole('button', { name: 'Add usual Fact' }).click();
    await p.getByLabel('What it is').fill(name);
    await p.getByLabel('Kind of value').click(); await p.getByRole('option', { name: kind, exact: true }).click();
    await more();
    await usual.getByRole('button', { name: 'Add usual Fact' }).last().click(); await settle(p);
  };
  await usual.getByText('None yet.').waitFor();
  await addUsual('Load', 'Number', async () => { await p.getByLabel('Unit (optional)').fill('kg'); });
  await addUsual('load', 'Text');
  await usual.getByText('This type has a Fact of that name already.').waitFor();
  check(await p.getByLabel('What it is').evaluate((input) => input === document.activeElement), 'the name to put right has the focus');
  await p.getByLabel('What it is').fill('Driver'); await p.getByLabel('Several can be true at once').check();
  await shot(p, '05d-usual-fact');
  await usual.getByRole('button', { name: 'Add usual Fact' }).last().click(); await settle(p);
  await usual.getByText('Text · several at once').waitFor();
  check(await usual.getByText('Number, in kg').isVisible(), 'both are listed, with what each holds');
  await usual.getByRole('button', { name: 'Edit Load' }).click();
  await p.getByLabel('Unit (optional)').fill('tonnes');
  await usual.getByRole('button', { name: 'Save', exact: true }).click();
  await usual.getByText('Number, in tonnes').waitFor();
  await usual.getByRole('button', { name: 'Remove Driver' }).click();
  await usual.getByRole('button', { name: 'Remove', exact: true }).click();
  await usual.getByRole('button', { name: 'Edit Driver' }).waitFor({ state: 'detached' });
  check((await status(p)).includes('Usual Fact removed.'), 'one is taken off the list');
  await shot(p, '05e-usual-facts');

  // 7. Nothing uses it, so it can be deleted.
  await p.getByRole('button', { name: 'Delete', exact: true }).click();
  await p.getByRole('button', { name: 'Delete type' }).click();
  await p.waitForURL(`${base}/document-types`); await settle(p);
  check((await status(p)).includes('Document type deleted.'), 'the unused type is deleted');
  const logged = sql(`SELECT string_agg(action, ',' ORDER BY id) FROM activity_log WHERE company_id = '${company}' AND subject_type = 'document_type'`);
  console.log('logged:', logged);
  check(logged.split(',').length === 14, 'every change is in the Activity log');

  // 8. On a phone.
  await p.setViewportSize({ width: 390, height: 844 });
  await p.goto(`${base}/document-types`); await settle(p);
  check(await p.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), 'the page does not scroll sideways on a phone');
  await shot(p, '06-phone');

  // 9. Jose, Staff, has no link and is refused.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  check(await jose.getByRole('link', { name: 'Document types' }).count() === 0, 'a Staff member has no link');
  const refused = await jose.goto(`${base}/document-types`);
  check(refused.status() === 403, 'and gets a 403');

  console.log('page errors:', JSON.stringify(errs));
  check(errs.length === 0, 'no page errors');
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
