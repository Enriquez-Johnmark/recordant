const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the staff console (W1.1, D-139): sign in as staff, the
// empty state, the New company form and its errors, creating companies,
// sorting, suspending behind its confirmation, password re-entry before a
// suspend (W1.9), reactivating, the keyboard path, and the phone layout.
// Needs a fresh database with one staff account and no companies:
//   ./target/debug/recordant migrate:fresh
//   ./target/debug/recordant staff:create ops@recordant.test "Maria Santos"
//   (then give it the password below and a verified address; README)
// Usage: node tests/browser/console-flow.cjs <screenshot-dir>
// DATABASE_URL (default: the README's local database) lets the check age a
// password re-entry, as ten minutes passing would.
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-console-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';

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

// Fictional companies, as a staff member would type them.
const companies = [
  { name: 'Dela Cruz Trading', legal: 'Dela Cruz Trading Corporation', tin: '123-456-789-000' },
  { name: 'Bautista Reyes Law', legal: 'Bautista Reyes and Partners Law Offices', tin: '234 567 890 00000' },
  { name: 'Pampanga Builders', legal: 'Pampanga Builders and Development Inc.', tin: '' },
  { name: 'Luzon Freight', legal: 'Luzon Freight Forwarders Co.', tin: '345678901' },
];

(async () => {
  const b = await launch();
  console.log('screenshots in', dir);
  const p = await b.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
  const errs = []; p.on('pageerror', e => errs.push(e.message));
  p.on('console', m => m.type() === 'error' && errs.push(m.text()));
  const shot = name => pictured(p, `${dir}/${name}.png`);

  await p.goto(`${base}/login`);
  await p.fill('#email', 'ops@recordant.test'); await p.fill('#password', 'correct horse battery');
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  // A passkey is offered first (W1.6); this check uses the app.
  await withTheApp(p);
  const secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  // First sign-in: save the recovery codes (W1.6).
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/console'); await p.waitForLoadState('networkidle');
  check(await p.getByRole('heading', { name: 'No companies yet' }).isVisible(), 'staff land on the console, which teaches the first step');
  check(await p.getByRole('link', { name: 'Companies' }).getAttribute('aria-current') === 'page', 'the current section is marked for assistive technology');
  await shot('01-empty');

  await p.getByRole('button', { name: 'New company' }).click();
  check(await p.evaluate(() => document.activeElement?.id) === 'name', 'opening the form puts the cursor in Name');
  await p.getByRole('button', { name: 'Create company' }).click();
  await p.getByText('The name field is required.').or(p.locator('[role=alert]').first()).waitFor();
  await p.fill('#name', 'Mindanao Agri'); await p.fill('#legal_name', 'Mindanao Agri Ventures Inc.'); await p.fill('#tin', '12-34');
  await p.getByRole('button', { name: 'Create company' }).click();
  await p.getByText(/Enter the TIN as 9 digits/).waitFor();
  await shot('02-form-errors');
  await p.getByRole('button', { name: 'Cancel' }).click();

  for (const c of companies) {
    const open = p.getByRole('button', { name: 'New company' });
    if (await open.isVisible()) await open.click();
    await p.fill('#name', c.name); await p.fill('#legal_name', c.legal); await p.fill('#tin', c.tin);
    await p.getByRole('button', { name: 'Create company' }).click();
    await p.getByText(`${c.name} was created.`).waitFor();
  }
  check(await p.locator('tbody tr').count() === companies.length, 'every new company is listed');
  check(await p.getByText('123-456-789-000').isVisible() && await p.getByText('234-567-890-00000').isVisible(), 'TINs are stored as digits and shown grouped');
  await shot('03-list');

  await p.getByRole('button', { name: /^Company/ }).click();
  check(await p.locator('th[aria-sort=descending]').count() === 1, 'a header sorts, and says which way');
  check((await p.locator('tbody tr td:first-child .font-medium').first().textContent()) === 'Pampanga Builders', 'names sort Z to A');
  await p.getByRole('button', { name: /^Company/ }).click();

  await p.getByRole('button', { name: 'Suspend Luzon Freight' }).click();
  await p.getByRole('dialog').waitFor(); await p.waitForTimeout(400);
  check(await p.getByRole('heading', { name: 'Suspend Luzon Freight?' }).isVisible(), 'suspending asks first, naming the company');
  await shot('04-suspend-dialog');
  await p.getByRole('button', { name: 'Keep it active' }).click();
  await p.getByRole('dialog').waitFor({ state: 'detached' });
  check(await p.getByRole('button', { name: 'Suspend Luzon Freight' }).isVisible(), 'keeping it active changes nothing');
  await p.getByRole('button', { name: 'Suspend Luzon Freight' }).click();
  await p.getByRole('button', { name: 'Suspend company' }).click();
  await p.getByText('The company is suspended.', { exact: false }).waitFor();
  await p.getByRole('dialog').waitFor({ state: 'detached' });
  check(await p.getByRole('button', { name: 'Reactivate Luzon Freight' }).isVisible(), 'a suspended company can be reactivated');
  check(await p.getByText(/3 active, 1 suspended/).isVisible(), 'the summary counts both');
  await shot('05-suspended');

  // Password re-entry (W1.9, D-143): signing in started ten minutes in which
  // no second password is asked for. Age this session's re-entry as ten
  // minutes passing would, then suspend again: the password is asked for,
  // and the suspend goes through once it is typed.
  await p.getByRole('button', { name: 'Reactivate Luzon Freight' }).click();
  await p.getByText('The company is active again.', { exact: false }).waitFor();
  const aged = execFileSync('psql', [db, '-c',
    `UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`]).toString();
  check(/UPDATE [1-9]/.test(aged), `the session's re-entry is aged (${aged.trim()})`);
  await p.getByRole('button', { name: 'Suspend Luzon Freight' }).click();
  await p.getByRole('button', { name: 'Suspend company' }).click();
  await p.getByRole('heading', { name: 'Enter your password to continue' }).waitFor(); await p.waitForTimeout(400);
  check(await p.evaluate(() => document.activeElement?.id) === 'reentry-password', 'the password is asked for, with focus in its field');
  check(await p.getByText(/3 active, 1 suspended/).count() === 0, 'nothing is suspended before the password is typed');
  await shot('05b-reentry');
  await p.fill('#reentry-password', 'not my password');
  await p.getByRole('button', { name: 'Continue' }).click();
  await p.getByText('That is not your current password.').waitFor();
  await p.waitForFunction(() => document.activeElement?.id === 'reentry-password');
  check(await p.getByRole('heading', { name: 'Enter your password to continue' }).isVisible(), 'a wrong password keeps the dialog open, with focus back in the field');
  await shot('05c-reentry-wrong');
  await p.fill('#reentry-password', 'correct horse battery');
  await p.getByRole('button', { name: 'Continue' }).click();
  await p.getByText('The company is suspended.', { exact: false }).waitFor();
  await p.getByRole('dialog').waitFor({ state: 'detached' });
  check(await p.getByText(/3 active, 1 suspended/).isVisible(), 'the right password sends the suspend again, and it is done');

  // A company's record is corrected in place, with a reason (D-264).
  await p.getByRole('button', { name: 'Correct the record of Dela Cruz Trading' }).click();
  const record = p.getByRole('form', { name: 'Correct the record of Dela Cruz Trading' });
  await record.waitFor();
  check(await p.evaluate(() => document.activeElement?.id.startsWith('correct-name-')), 'the form opens with focus in the name');
  await record.getByRole('button', { name: 'Save the correction' }).click();
  await p.waitForFunction(() => document.querySelector('[id^="correct-reason-"][aria-invalid]'));
  await record.getByLabel('Registered name').fill('Dela Cruz Trading and Services Inc.');
  await record.getByLabel('Who asked, and why').fill('Jose Reyes, after its new registration');
  await shot('05d-correct');
  await record.getByRole('button', { name: 'Save the correction' }).click();
  await p.getByText('The company’s record is corrected.', { exact: false }).waitFor();
  check(await p.getByText('Dela Cruz Trading and Services Inc.').isVisible(), 'the row says what was typed');
  check(await p.waitForFunction(() => document.activeElement?.hasAttribute('data-correct')).then(() => true), 'and the keyboard is back on its button');

  // Keyboard: from the top, a link past the sidebar comes first, then the current section.
  await p.goto(`${base}/console`); await p.getByRole('link', { name: 'Companies' }).waitFor(); await p.keyboard.press('Tab');
  const skip = p.getByRole('link', { name: 'Skip to the page' });
  const seen = await skip.boundingBox();
  check(await skip.evaluate((link) => link === document.activeElement) && seen.width > 100 && seen.height > 24, 'the first stop is a link past the sidebar, and it is seen');
  await shot('06-skip-to-the-page');
  await p.keyboard.press('Enter');
  check(await p.evaluate(() => document.activeElement?.tagName === 'MAIN') && (await skip.boundingBox()).width <= 1, 'it leads to the page, and is out of sight again');
  await p.keyboard.press('Tab');
  check(await p.evaluate(() => !!document.activeElement?.closest('main') && document.activeElement.tagName !== 'MAIN'), 'and the next stop is in the page');
  check(p.url() === `${base}/console`, 'the address stays as it was');
  await p.goto(`${base}/console`); await p.getByRole('link', { name: 'Companies' }).waitFor(); await p.keyboard.press('Tab'); await p.keyboard.press('Tab');
  const first = await p.evaluate(() => `${document.activeElement?.textContent?.trim()} ${document.activeElement?.getAttribute('aria-current')}`);
  check(first === 'Companies page', `the next stop is the current section (${first})`);
  await shot('06-keyboard-focus');

  await p.setViewportSize({ width: 390, height: 844 });
  await p.reload(); await p.waitForLoadState('networkidle');
  await shot('07-phone');
  // The table may scroll inside its own box; the page itself must not.
  const width = await p.evaluate(() => document.documentElement.scrollWidth);
  check(width <= 390, `the page itself does not scroll sideways on a phone (${width}px wide)`);

  // On a phone the sidebar opens from the Menu button (D-142).
  await p.getByRole('button', { name: 'Menu' }).click();
  const menu = p.getByRole('dialog', { name: 'Menu' });
  await menu.waitFor();
  check(await menu.getByRole('link', { name: 'Companies' }).getAttribute('aria-current') === 'page', 'the phone menu marks the current section');
  check(await p.evaluate(() => Boolean(document.activeElement?.closest('[role=dialog]'))), 'focus moves into the menu');
  await p.waitForTimeout(400); await shot('08-phone-menu');
  await p.keyboard.press('Escape'); await menu.waitFor({ state: 'detached' });
  // The menu gives the focus back just after it is gone.
  const back = await p.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Menu', undefined, { timeout: 5000 }).then(() => true, () => false);
  check(back, 'Esc closes the menu and returns focus to its button');

  // The re-entry dialog on a phone; Cancel sends nothing.
  execFileSync('psql', [db, '-qc',
    `UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`]);
  await p.getByRole('button', { name: 'Suspend Dela Cruz Trading' }).click();
  await p.getByRole('button', { name: 'Suspend company' }).click();
  await p.getByRole('heading', { name: 'Enter your password to continue' }).waitFor(); await p.waitForTimeout(400);
  await shot('09-phone-reentry');
  await p.getByRole('button', { name: 'Cancel' }).click();
  await p.getByRole('dialog').waitFor({ state: 'detached' });
  check(await p.getByRole('button', { name: 'Suspend Dela Cruz Trading' }).isVisible() && await p.getByText(/3 active, 1 suspended/).isVisible(),
    'cancelling the password leaves the company as it was');

  await p.getByRole('button', { name: 'Reactivate Luzon Freight' }).click();
  await p.getByText('The company is active again.', { exact: false }).waitFor();
  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
