const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the People, Roles and Company settings pages (W7.1,
// D-165): the demo admin gives Jose another role with her password asked for
// in between, resets his two-step sign-in, is warned before deactivating the
// only manager of a Confidential folder, finds his open window closed and his
// sign-in refused with the reason, and reactivates him. She adds a role from
// Viewer, renames it, is refused a taken name, and deletes it. She shortens
// the idle time. All of it is checked with axe, by keyboard and on a phone.
// Needs the web server on a
// fresh database with the demo seed; the check adds people and a Folder with
// `psql`.
// Usage: node tests/browser/people-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { accessible, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-people-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const board = '01KC00000000000000000FDP01';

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
async function seen(locator, what) { await locator.waitFor({ timeout: 5000 }).catch(() => null); check(await locator.isVisible(), what); }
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
  for (const [name, email, role] of [['Jose Reyes', 'jose@acme.test', 'Staff'], ['Vera Cruz', 'vera@acme.test', 'Viewer'], ['Maria Concepcion de los Santos-Villanueva', 'maria.concepcion.delossantos@acme.test', 'Staff']]) {
    sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
         SELECT '${name}', '${email}', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'
         ON CONFLICT DO NOTHING`);
    sql(`INSERT INTO memberships (company_id, user_id, role_id)
         SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = '${role}'
         WHERE u.email = '${email}' ON CONFLICT DO NOTHING`);
  }
  // Board: Confidential, and Jose alone manages it.
  sql(`INSERT INTO folders (company_id, id, name, restricted) VALUES ('${company}', '${board}', 'Board', true)`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
       SELECT '${company}', '01KC00000000000000000GRP01', '${board}', id, 'manage' FROM users WHERE email = 'jose@acme.test'`);
  sql(`UPDATE folders SET marked_confidential = true WHERE id = '${board}'`);

  const b = await launch();
  console.log('screenshots in', dir);
  const jose = await b.newPage({ viewport: { width: 1280, height: 860 }, deviceScaleFactor: scale });
  await signIn(jose, 'jose@acme.test');
  check(await jose.getByRole('link', { name: 'People' }).count() === 0, 'Jose, Staff, has no People link');
  check(await jose.getByRole('link', { name: 'Company settings' }).count() === 0, 'nor Company settings');
  check(await jose.getByRole('link', { name: 'Usage' }).count() === 0, 'nor Usage');

  const p = await b.newPage({ viewport: { width: 1280, height: 860 }, deviceScaleFactor: scale });
  const errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  p.on('console', (m) => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errors.push(m.text()));
  await signIn(p, 'demo@acme.test');
  const row = (name) => p.getByRole('listitem').filter({ hasText: name });
  const shot = (name) => p.screenshot({ path: path.join(dir, `${name}.png`), fullPage: true });
  const status = (text) => p.locator('output', { hasText: text }).waitFor();

  // People: her own row has no Manage.
  await p.getByRole('link', { name: 'People' }).click(); await p.waitForURL('**/people');
  await accessible(p, 'the People page');
  await shot('01-people');
  check(await row('Demo User').getByRole('button').count() === 0, 'nobody manages themselves');

  // Another role for Vera, from the keyboard, with the password in between.
  await reach(p, p.getByRole('button', { name: 'Manage Vera Cruz' }), 'Vera’s Manage button');
  await p.keyboard.press('Enter');
  await accessible(p, 'the open row');
  await shot('02-manage');
  check(await row('Vera Cruz').getByRole('button', { name: 'Change role' }).isDisabled(), 'Change role waits for another role');
  await row('Vera Cruz').getByRole('combobox').press('Enter');
  await p.getByRole('option', { name: 'Admin' }).click();
  await seen(row('Vera Cruz').getByText('They will run the company'), 'choosing Admin says what it means');
  await shot('03-admin-chosen');
  await row('Vera Cruz').getByRole('combobox').press('Enter');
  await p.getByRole('option', { name: 'Staff' }).click();
  // More than ten minutes since she typed her password.
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await row('Vera Cruz').getByRole('button', { name: 'Change role' }).click();
  await p.getByRole('dialog').waitFor(); await accessible(p, 'the password dialog');
  await p.fill('#reentry-password', password); await p.keyboard.press('Enter');
  await status('Role changed');
  check(sql(`SELECT r.name FROM memberships m JOIN roles r ON r.id = m.role_id JOIN users u ON u.id = m.user_id WHERE u.email = 'vera@acme.test'`) === 'Staff', 'Vera is Staff');
  check(await p.getByRole('button', { name: 'Manage Vera Cruz' }).evaluate((e) => e === document.activeElement), 'focus is back on her Manage button');

  // Two-step reset, confirmed in place.
  await p.getByRole('button', { name: 'Manage Vera Cruz' }).click();
  await p.getByRole('button', { name: 'Reset two-step sign-in of Vera Cruz' }).click();
  await shot('04-reset');
  await p.getByRole('button', { name: 'Reset two-step sign-in', exact: true }).click();
  await status('Two-step sign-in reset');

  // Deactivating Jose names the folder only he manages.
  await p.getByRole('button', { name: 'Manage Jose Reyes' }).click();
  await p.getByRole('button', { name: 'Deactivate Jose Reyes' }).click();
  await seen(p.getByText('Nobody else manages the Confidential folder Board.'), 'the warning names the Confidential folder');
  await accessible(p, 'the deactivation warning');
  await shot('05-deactivate');
  await p.getByRole('button', { name: 'Deactivate Jose Reyes' }).click();
  await status('Deactivated.');
  await shot('06-deactivated');
  await jose.goto(`${base}/inbox`); await jose.waitForURL('**/login');
  check(true, 'his open window is signed out at the next page');
  await jose.fill('#email', 'jose@acme.test'); await jose.fill('#password', password); await jose.click('button[type=submit]');
  await jose.getByText('Your access has been turned off').waitFor();
  await jose.screenshot({ path: path.join(dir, '07-refused.png') });
  check(true, 'signing in says his access was turned off');
  await p.goto(`${base}/people`);
  check((await p.getByRole('listitem').filter({ hasText: '@acme.test' }).last().textContent()).includes('Jose'), 'he is last on the list');
  await p.getByRole('button', { name: 'Manage Jose Reyes' }).click();
  await accessible(p, 'a deactivated person');
  await shot('08-manage-deactivated');
  await p.getByRole('button', { name: 'Reactivate Jose Reyes' }).click();
  await status('Reactivated.');

  // Roles.
  await p.getByRole('link', { name: 'Roles' }).click(); await p.waitForURL('**/roles');
  check(await p.getByRole('link', { name: 'People', exact: true }).first().getAttribute('aria-current') === 'page', 'the sidebar stays on People');
  await accessible(p, 'the Roles page');
  await shot('09-roles');
  await p.getByRole('button', { name: 'New role' }).click();
  await p.keyboard.type('staff');
  await p.getByRole('combobox', { name: 'Start from' }).click();
  await p.getByRole('option', { name: 'Viewer' }).click();
  check(!await p.getByRole('checkbox', { name: /Download originals/ }).isChecked(), 'starting from Viewer ticks what a Viewer may do');
  await p.getByRole('checkbox', { name: /^Export/ }).check();
  await accessible(p, 'the new role form');
  await p.getByRole('button', { name: 'Add role' }).click();
  await p.getByText('There is already a role with this name.').waitFor();
  await shot('10-new-role');
  await p.getByLabel('Name', { exact: true }).fill('Records clerk');
  await p.keyboard.press('Enter');
  await status('Role added');
  await p.getByRole('button', { name: 'Edit Records clerk' }).click();
  await p.getByLabel('Name', { exact: true }).fill('Archivist');
  await shot('11-edit-role');
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await p.getByRole('button', { name: 'Save role' }).click();
  await p.fill('#reentry-password', password); await p.keyboard.press('Enter');
  await status('Role saved');
  check(await p.getByRole('button', { name: 'Delete Staff' }).count() === 0, 'a preset has no Delete');
  await p.getByRole('button', { name: 'Delete Archivist' }).click();
  await shot('12-delete-role');
  await p.getByRole('button', { name: 'Delete role' }).click();
  await status('Role deleted');
  check(await p.getByText('Archivist').count() === 0, 'the role is gone');

  // Company settings.
  await p.getByRole('link', { name: 'Company settings' }).click(); await p.waitForURL('**/company-settings');
  await accessible(p, 'the Company settings page');
  await shot('13-settings');
  const save = p.getByRole('region', { name: 'Signing out when idle' }).getByRole('button', { name: 'Save' });
  check(await save.isDisabled(), 'Save waits for a change');
  await p.getByRole('combobox', { name: 'Idle time' }).click();
  await p.getByRole('option', { name: '15 minutes' }).click();
  await save.click();
  await status('Saved.');
  check(sql(`SELECT idle_minutes FROM companies WHERE id = '${company}'`) === '15', 'the idle time is 15 minutes');

  await p.getByRole('button', { name: 'Stop the weekly email' }).click();
  await p.getByRole('button', { name: 'Send it every week' }).waitFor();
  check(sql(`SELECT fingerprint_emails FROM companies WHERE id = '${company}'`) === 'f', 'the weekly fingerprint is off');
  await p.getByRole('button', { name: 'Send it every week' }).click();
  await p.getByRole('button', { name: 'Stop the weekly email' }).waitFor();
  check(sql(`SELECT fingerprint_emails FROM companies WHERE id = '${company}'`) === 't', 'the weekly fingerprint is on again');

  // The Activity page tells it all in plain sentences.
  await p.goto(`${base}/activity`);
  for (const sentence of ['changed the role of Vera Cruz from Viewer to Staff', 'deactivated Jose Reyes (Staff)', 'reactivated Jose Reyes (Staff)', 'added the role Records clerk', 'renamed the role Records clerk to Archivist', 'deleted the role Archivist', 'changed how long people may be idle', 'turned off the weekly email with this log’s fingerprint']) {
    check(await p.getByText(sentence).count() > 0, `Activity says “${sentence}”`);
  }
  await shot('14-activity');

  // On a low laptop the sections scroll, and Sign out stays in reach.
  await p.setViewportSize({ width: 1366, height: 560 });
  await p.goto(`${base}/company-settings`);
  await p.getByRole('heading', { name: 'Company settings', level: 1 }).waitFor();
  for (const [what, it] of [['Sign out', p.locator('aside').getByRole('button', { name: 'Sign out' })], ['the current section', p.locator('aside [aria-current="page"]')]]) {
    const box = await it.boundingBox();
    if (box.y < 0 || box.y + box.height > 560) throw new Error(`failed: ${what} is out of reach in a low window`);
    // Not only there but on top, so that a mouse reaches it.
    await it.click({ trial: true, timeout: 5000 });
  }
  await shot('15-low-window');

  // On a phone.
  await p.setViewportSize({ width: 390, height: 844 });
  for (const [name, where, open] of [['15-phone-people', '/people', 'Manage Maria'], ['16-phone-roles', '/roles', 'Edit Staff'], ['17-phone-settings', '/company-settings', null]]) {
    await p.goto(base + where); await p.waitForLoadState('networkidle');
    if (open) await p.getByRole('button', { name: open }).click();
    if (where === '/people') await p.getByRole('button', { name: /^Deactivate Maria/ }).click();
    await accessible(p, `${where} on a phone`);
    await shot(name);
    check(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${where} does not scroll sideways`);
  }
  check(errors.length === 0, `no page errors ${errors.join(' ')}`);
  await b.close();
})().catch((e) => { console.error(e); process.exit(1); });
