const { launch, browser } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of two-step sign-in (W1.6, D-144): the first sign-in
// enrols an authenticator and shows ten recovery codes once (copy,
// download, the "saved" tick, the keyboard path); a recovery code then signs
// in once at the code step; the Account page counts the codes left, warns
// when few are left, and makes new ones behind a password re-entry (W1.9);
// the authenticator app is replaced in place; and the phone layout, signed
// in with the new app.
// Needs a fresh database with one staff account (as console-flow.cjs).
// Usage: node tests/browser/two-step-flow.cjs <screenshot-dir>
// DATABASE_URL (default: the README's local database) lets the check clear
// the codes, so the phone pass sees the codes page too.
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-two-step-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const email = 'ops@recordant.test';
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

async function passwordStep(p) {
  await p.goto(`${base}/login`);
  await p.fill('#email', email); await p.fill('#password', password);
  await p.click('button[type=submit]');
}
async function signOut(p) {
  await p.getByRole('button', { name: 'Sign out' }).click();
  await p.waitForURL(u => u.pathname === '/');
}
async function shownCodes(p) {
  return (await p.getByRole('list', { name: 'Recovery codes' }).getByRole('listitem').allTextContents()).map(c => c.trim());
}

(async () => {
  const b = await launch();
  console.log('screenshots in', dir);
  const context = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale, acceptDownloads: true });
  // Only Chromium lets a check read the clipboard back.
  if (browser === 'chromium') await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: base });
  const p = await context.newPage();
  const errs = []; p.on('pageerror', e => errs.push(e.message));
  p.on('console', m => m.type() === 'error' && errs.push(m.text()));
  const shot = name => pictured(p, `${dir}/${name}.png`);

  // First sign-in: enrol, then the codes, shown once.
  await passwordStep(p); await p.waitForURL('**/mfa/setup');
  // A passkey is offered first (W1.6); this check uses the app.
  await p.getByRole('button', { name: 'Use an authenticator app instead' }).click();
  let secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.waitForLoadState('networkidle');
  const codes = await shownCodes(p);
  check(codes.length === 10 && codes.every(c => /^[a-hjkmnp-z2-9]{5}-[a-hjkmnp-z2-9]{5}$/.test(c)), 'ten codes in two groups, without look-alikes');
  const cont = p.getByRole('button', { name: 'Continue' });
  check(await cont.isDisabled(), 'Continue waits for the "saved" tick');
  await shot('01-codes');

  await p.getByRole('button', { name: 'Copy' }).click();
  await p.getByRole('button', { name: 'Copied' }).waitFor();
  const copied = browser === 'chromium' ? await p.evaluate(() => navigator.clipboard.readText()) : null;
  if (copied !== null) check(codes.every(c => copied.includes(c)), 'Copy puts every code on the clipboard');
  const [download] = await Promise.all([p.waitForEvent('download'), p.getByRole('button', { name: 'Download' }).click()]);
  const file = fs.readFileSync(await download.path(), 'utf8');
  check(download.suggestedFilename() === 'recordant-recovery-codes.txt' && codes.every(c => file.includes(c)), 'Download gives a text file of the codes');
  await shot('02-codes-copied');

  // The keyboard path: Tab to the tick, Space, Tab to Continue, Enter.
  await p.getByRole('button', { name: 'Download' }).focus();
  await p.keyboard.press('Tab');
  check(await p.evaluate(() => document.activeElement?.id === 'saved'), 'Tab reaches the tick after Download');
  await p.keyboard.press('Space');
  check(await cont.isEnabled(), 'the tick enables Continue');
  await p.keyboard.press('Tab'); await p.keyboard.press('Enter');
  await p.waitForURL('**/console'); await p.waitForLoadState('networkidle');
  check(true, 'saving the codes signs in');

  // A recovery code at the code step, once.
  await signOut(p);
  await passwordStep(p); await p.waitForURL('**/login/mfa'); await p.waitForLoadState('networkidle');
  await shot('03-code-step');
  await p.getByRole('button', { name: 'Use a recovery code' }).click();
  await p.getByRole('heading', { name: 'Enter a recovery code' }).waitFor();
  await p.fill('#code', 'zzzzz-zzzzz'); await p.click('button[type=submit]');
  await p.getByText("That recovery code isn't valid, or it was used already.").waitFor();
  check(await p.getByRole('heading', { name: 'Enter a recovery code' }).isVisible(), 'a wrong code keeps the recovery form, with the error');
  await shot('04-recovery-wrong');
  await p.fill('#code', codes[0].toUpperCase().replace('-', ' ')); await p.click('button[type=submit]');
  await p.waitForURL('**/console');
  check(true, 'a saved code signs in, typed in capitals with a space');

  await signOut(p);
  await passwordStep(p); await p.waitForURL('**/login/mfa');
  await p.getByRole('button', { name: 'Use a recovery code' }).click();
  await p.fill('#code', codes[0]); await p.click('button[type=submit]');
  await p.getByText('used already').waitFor();
  check(true, 'the same code does not work twice');
  await p.getByRole('button', { name: 'Use your authenticator app instead' }).click();
  await p.getByLabel('6-digit code').waitFor();
  check(true, 'and the app code form is one click back');

  // The Account page: how many are left, a warning when few are, new codes.
  await new Promise(r => setTimeout(r, 31000 - (Date.now() % 30000)));
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]'); await p.waitForURL('**/console');
  await p.goto(`${base}/account`); await p.waitForLoadState('networkidle');
  const twoStep = p.locator('section[aria-labelledby=two-step-title]');
  check(await twoStep.getByText('9 of 10 left.').isVisible(), 'the Account page counts the codes left');
  check(!(await twoStep.getByText('Running low').isVisible()), 'no warning with 9 left');
  const sql = (q) => execFileSync('psql', [db, '-qc', q]);
  sql(`UPDATE recovery_codes SET used_at = now() WHERE code_hash IN (SELECT code_hash FROM recovery_codes WHERE used_at IS NULL AND user_id = (SELECT id FROM users WHERE email = '${email}') LIMIT 6)`);
  await p.reload(); await p.waitForLoadState('networkidle');
  check(await twoStep.getByText('Running low').isVisible() && await twoStep.getByText('3 of 10 left. Make new codes before you run out.').isVisible(), 'at 3 left the page warns');
  await pictured(twoStep, `${dir}/06-account-low.png`, { fullPage: false });

  // Ten minutes after the last password: making codes asks for it again.
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE user_id = (SELECT id FROM users WHERE email = '${email}')`);
  await twoStep.getByRole('button', { name: 'Make new codes' }).click();
  check(await p.getByText('Your current recovery codes will stop working').isVisible(), 'making new codes asks first, in place');
  check(await p.evaluate(() => document.activeElement?.textContent === 'Make new codes'), 'focus moves to the confirming button');
  await twoStep.getByRole('button', { name: 'Make new codes' }).click();
  const dialog = p.getByRole('dialog', { name: 'Enter your password to continue' });
  await dialog.waitFor();
  await shot('07-account-reentry');
  await dialog.getByLabel('Your password').fill(password); await dialog.getByRole('button', { name: 'Continue' }).click();
  await p.getByText('You have ten new recovery codes. Your old codes no longer work.').waitFor();
  const fresh = await shownCodes(p);
  check(fresh.length === 10 && !fresh.includes(codes[1]), 'after the password, ten new codes are shown');
  check(await twoStep.getByText('10 of 10 left.').isVisible(), 'and counted');
  await shot('08-account-new-codes');
  await twoStep.getByRole('button', { name: "I've saved them" }).click();
  check(await twoStep.getByRole('button', { name: 'Make new codes' }).isVisible(), '"I\'ve saved them" puts the button back');
  await p.reload(); await p.waitForLoadState('networkidle');
  check(await p.getByRole('list', { name: 'Recovery codes' }).count() === 0, 'the codes are not shown again');

  // Replacing the authenticator app, in place.
  await twoStep.getByRole('button', { name: 'Replace', exact: true }).click();
  await twoStep.getByText('Your current app keeps working until you enter a code from the new one.').waitFor();
  check(await p.evaluate(() => document.activeElement?.textContent?.startsWith('Your current app keeps working')), 'focus moves to the new instructions');
  const newSecret = (await twoStep.locator('code').textContent()).trim();
  check(newSecret !== secret && await twoStep.getByRole('img', { name: 'QR code for your new authenticator app' }).isVisible(), 'a new QR code and key are shown');
  await p.fill('#new-app-code', totp(secret)); await twoStep.getByRole('button', { name: 'Replace app' }).click();
  await twoStep.getByText("That code isn't valid. Check the code in your new authenticator app").waitFor();
  check(true, 'a code from the old app does not finish it');
  await pictured(twoStep, `${dir}/10-account-replace-app.png`, { fullPage: false });
  await p.fill('#new-app-code', totp(newSecret)); await twoStep.getByRole('button', { name: 'Replace app' }).click();
  await p.getByText('Your authenticator app has been replaced. Codes from the old one no longer work.').waitFor();
  check(await twoStep.getByRole('button', { name: 'Replace', exact: true }).isVisible(), 'a code from the new app replaces it');
  secret = newSecret;
  check(errs.length === 0, `no console errors on the laptop ${errs.join(' | ')}`);

  // The phone: the codes page and the code step at 390px.
  execFileSync('psql', [db, '-qc', `DELETE FROM recovery_codes WHERE user_id = (SELECT id FROM users WHERE email = '${email}')`]);
  const phone = await b.newPage({ viewport: { width: 390, height: 844 }, deviceScaleFactor: scale });
  const phoneErrs = []; phone.on('pageerror', e => phoneErrs.push(e.message));
  await new Promise(r => setTimeout(r, 31000 - (Date.now() % 30000)));
  await passwordStep(phone); await phone.waitForURL('**/login/mfa');
  await phone.fill('#code', totp(secret)); await phone.click('button[type=submit]');
  await phone.waitForURL('**/mfa/recovery-codes'); await phone.waitForLoadState('networkidle');
  const fits = await phone.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
  check(fits, 'the codes page fits a 390px phone');
  await pictured(phone, `${dir}/05-phone-codes.png`);
  await phone.check('#saved'); await phone.click('button[type=submit]'); await phone.waitForURL('**/console');
  await phone.goto(`${base}/account`); await phone.waitForLoadState('networkidle');
  check(await phone.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), 'the Account page fits a 390px phone');
  await phone.locator('section[aria-labelledby=two-step-title]').scrollIntoViewIfNeeded();
  await pictured(phone, `${dir}/09-phone-account.png`);
  check(phoneErrs.length === 0, `no console errors on the phone ${phoneErrs.join(' | ')}`);

  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
