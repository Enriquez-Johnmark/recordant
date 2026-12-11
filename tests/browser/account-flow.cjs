const { chromium } = require('playwright');
const crypto = require('crypto');
// Browser check of the Account page (W1.7, D-141): staff signed in on two
// devices see both, sign out the other behind their password (a wrong one is
// refused), and change their password; a company user reaches the same page
// from the Inbox, and it fits a phone, where the sidebar opens from Menu. Run by hand, like console-flow.cjs (see
// README). Needs a fresh database with the staff account of console-flow.cjs
// and the demo seed's demo@acme.test, both with the password below.
// Usage: node tests/browser/account-flow.cjs <screenshot-dir>
const fs = require('fs');
const os = require('os');
const path = require('path');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-account-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const password = 'correct horse battery';
const firefoxOnWindows = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0';
const safariOnIphone = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1';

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
// A code works once per 30-second step, so a second device waits for the next.
const nextStep = () => new Promise(r => setTimeout(r, 30000 - (Date.now() % 30000) + 1000));

async function device(browser, userAgent, viewport, errs) {
  const context = await browser.newContext({ userAgent, viewport, deviceScaleFactor: scale });
  const page = await context.newPage();
  page.on('pageerror', e => errs.push(e.message));
  page.on('console', m => m.type() === 'error' && errs.push(m.text()));
  return page;
}

/** Sign in; enrol an authenticator the first time. Returns the secret. */
async function signIn(p, email, secret) {
  await p.goto(`${base}/login`);
  await p.fill('#email', email); await p.fill('#password', password);
  await p.click('button[type=submit]');
  await p.waitForURL(/\/(mfa\/setup|login\/mfa)$/);
  const first = !secret;
  if (first) {
    // A passkey is offered first (W1.6); this check uses the app.
    await p.getByRole('button', { name: 'Use an authenticator app instead' }).click();
    secret = (await p.textContent('code')).trim();
  }
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  // First sign-in: save the recovery codes (W1.6).
  if (first) { await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]'); }
  await p.waitForURL(/\/(console|inbox)$/); await p.waitForLoadState('networkidle');
  return secret;
}

(async () => {
  const b = await chromium.launch();
  console.log('screenshots in', dir);
  const errs = [];
  const desktop = { width: 1440, height: 900 };
  const laptop = await device(b, firefoxOnWindows, desktop, errs);
  const shot = (p, name) => p.screenshot({ path: `${dir}/${name}.png`, fullPage: true });

  const secret = await signIn(laptop, 'ops@recordant.test');
  await laptop.getByRole('link', { name: /Account of Maria Santos/ }).click();
  await laptop.waitForURL('**/account'); await laptop.waitForLoadState('networkidle');
  check(await laptop.getByRole('link', { name: 'Account', exact: true }).getAttribute('aria-current') === 'page', 'the name opens the Account page, marked as the current section');
  check(await laptop.getByText('No other devices are signed in.').isVisible(), 'one device: nothing else to sign out');

  await nextStep();
  const phone = await device(b, safariOnIphone, { width: 390, height: 844 }, errs);
  await signIn(phone, 'ops@recordant.test', secret);

  await laptop.reload(); await laptop.waitForLoadState('networkidle');
  const rows = laptop.locator('section[aria-labelledby=devices-title] li');
  check(await rows.count() === 2, 'both devices are listed');
  check((await rows.nth(0).textContent()).includes('Firefox on Windows') && (await rows.nth(0).textContent()).includes('This device'), 'this device comes first, marked');
  check((await rows.nth(1).textContent()).includes('Safari on iPhone'), 'the phone is described as people know it');
  await shot(laptop, '01-devices');

  // Keyboard: Tab reaches the action, Enter opens the password field in place.
  await laptop.locator('body').click({ position: { x: 5, y: 300 } });
  let focused = '';
  for (let i = 0; i < 20 && focused !== 'Sign out other devices'; i++) {
    await laptop.keyboard.press('Tab');
    focused = await laptop.evaluate(() => document.activeElement?.textContent?.trim() ?? '');
  }
  check(focused === 'Sign out other devices', 'Tab reaches Sign out other devices');
  const ring = await laptop.evaluate(() => getComputedStyle(document.activeElement).boxShadow + getComputedStyle(document.activeElement).outlineStyle);
  check(ring !== 'nonenone', 'the focused button shows a focus ring');
  await laptop.keyboard.press('Enter');
  check(await laptop.evaluate(() => document.activeElement?.id) === 'others-password', 'the password field opens in place with the cursor in it');

  await laptop.keyboard.type('not my password'); await laptop.keyboard.press('Enter');
  await laptop.getByText('That is not your current password.').waitFor();
  await shot(laptop, '02-wrong-password');

  await laptop.fill('#others-password', password);
  await laptop.locator('#sign-out-others').getByRole('button', { name: 'Sign out other devices' }).click();
  await laptop.getByText('Your other devices are signed out.').waitFor();
  check(await rows.count() === 1 && await laptop.getByText('No other devices are signed in.').isVisible(), 'only this device is left');
  await shot(laptop, '03-others-signed-out');

  await phone.goto(`${base}/console`);
  check(phone.url().endsWith('/login'), 'the phone is signed out');

  await laptop.fill('#current_password', password);
  await laptop.fill('#password', 'short'); await laptop.fill('#password_confirmation', 'short');
  await laptop.getByRole('button', { name: 'Change password' }).click();
  await laptop.getByText(/at least 12/).waitFor();
  check(await laptop.inputValue('#current_password') === '', 'a refused change clears the password fields');
  await shot(laptop, '04-password-errors');
  await laptop.fill('#current_password', password);
  await laptop.fill('#password', 'quiet lanterns over pasig'); await laptop.fill('#password_confirmation', 'quiet lanterns over pasig');
  await laptop.getByRole('button', { name: 'Change password' }).click();
  await laptop.getByText('Your password has been changed, and your other devices are signed out.').waitFor();
  check(laptop.url().endsWith('/account'), 'this device stays signed in after the change');

  // A company user, on a phone, from the Inbox.
  const member = await device(b, safariOnIphone, { width: 390, height: 844 }, errs);
  await signIn(member, 'demo@acme.test');
  await member.goto(`${base}/account`); await member.waitForLoadState('networkidle');
  await member.getByRole('button', { name: 'Menu' }).click();
  const menu = member.getByRole('dialog', { name: 'Menu' });
  await menu.waitFor();
  check(await menu.getByRole('link', { name: 'Inbox' }).isVisible(), 'a company user has the Inbox beside Account');
  check(await menu.getByText('Dela Cruz Trading').isVisible(), 'the menu names the company being worked in');
  await member.waitForTimeout(400); await shot(member, '07-company-phone-menu');
  await member.keyboard.press('Escape'); await menu.waitFor({ state: 'detached' });
  const width = await member.evaluate(() => document.documentElement.scrollWidth);
  check(width <= 390, `the page fits a phone (${width}px wide)`);
  await shot(member, '05-company-phone');
  await member.setViewportSize(desktop); await shot(member, '06-company-desktop');

  check(errs.length === 0, `no browser errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
