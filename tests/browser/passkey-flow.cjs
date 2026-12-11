const { chromium } = require('playwright');
// Browser check of passkeys (W1.6, D-144), with Chrome's virtual
// authenticator in place of a phone: the first sign-in offers a passkey
// first and adds one under the name given; the next sign-in asks for it and
// signs in with it; a passkey prompt that fails says so and leaves the other
// ways in; on the Account page, another passkey is added after a password
// re-entry, an app is set up, and each is removed, never the last way in;
// and the phone layout of these pages. Run by hand, like the other
// checks (see README).
// Needs a fresh database with one staff account (as console-flow.cjs), and
// the server on http://localhost:8000 with APP_URL set to that address:
// passkeys belong to a domain name, never an IP address.
// Usage: node tests/browser/passkey-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const crypto = require('crypto');
const fs = require('fs');
const os = require('os');
const path = require('path');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-passkey-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://localhost:8000';
const email = 'ops@recordant.test';
const password = 'correct horse battery';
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

async function passwordStep(p) {
  await p.goto(`${base}/login`);
  await p.fill('#email', email); await p.fill('#password', password);
  await p.click('button[type=submit]');
}

/** A platform authenticator that checks who the person is, like a phone. */
async function addPhone(p) {
  const cdp = await p.context().newCDPSession(p);
  await cdp.send('WebAuthn.enable');
  const { authenticatorId } = await cdp.send('WebAuthn.addVirtualAuthenticator', {
    options: {
      protocol: 'ctap2', transport: 'internal', hasResidentKey: true,
      hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true,
    },
  });
  return { cdp, authenticatorId };
}

(async () => {
  const b = await chromium.launch();
  console.log('screenshots in', dir);
  const context = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
  const p = await context.newPage();
  const errs = []; p.on('pageerror', e => errs.push(e.message));
  p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
  const shot = name => p.screenshot({ path: `${dir}/${name}.png`, fullPage: true });
  let phone = await addPhone(p);

  // First sign-in: a passkey is offered first, named after the device.
  await passwordStep(p); await p.waitForURL('**/mfa/setup'); await p.waitForLoadState('networkidle');
  check(await p.getByRole('heading', { name: 'Set up two-step sign-in' }).isVisible(), 'the setup page asks for a second step');
  const name = p.getByLabel('Passkey name');
  check((await name.inputValue()).length > 0, `the passkey has a first name ("${await name.inputValue()}")`);
  check(await p.getByRole('button', { name: 'Use an authenticator app instead' }).isVisible(), 'the app is the other way');
  await shot('01-setup-passkey');

  // The app way is one click away, and back.
  await p.getByRole('button', { name: 'Use an authenticator app instead' }).click();
  check(await p.getByAltText('QR code for your authenticator app').isVisible(), 'the app way shows its QR code');
  await p.getByRole('button', { name: 'Use a passkey instead (recommended)' }).click();

  // The setup page on a phone.
  await p.setViewportSize({ width: 390, height: 844 });
  check(!(await p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)), 'the setup page fits a phone');
  await shot('01b-setup-passkey-phone');
  await p.setViewportSize({ width: 1440, height: 900 });

  await name.fill('Work laptop');
  await p.getByRole('button', { name: 'Add passkey' }).click();
  await p.waitForURL('**/mfa/recovery-codes'); await p.waitForLoadState('networkidle');
  const { credentials } = await phone.cdp.send('WebAuthn.getCredentials', { authenticatorId: phone.authenticatorId });
  check(credentials.length === 1, 'the device holds one passkey');
  await p.check('#saved'); await p.getByRole('button', { name: 'Continue' }).click();
  await p.waitForURL('**/console'); await p.waitForLoadState('networkidle');
  check(true, 'the first passkey and saved codes sign in');
  await p.getByRole('button', { name: 'Sign out' }).click(); await p.waitForURL(u => u.pathname === '/');

  // The next sign-in asks for the passkey first.
  await passwordStep(p); await p.waitForURL('**/login/mfa'); await p.waitForLoadState('networkidle');
  check(await p.getByRole('heading', { name: 'Use your passkey' }).isVisible(), 'the passkey is asked for first');
  check(await p.getByRole('button', { name: 'Use a recovery code' }).isVisible(), 'a recovery code is the other way');
  check(!(await p.getByRole('button', { name: 'Use your authenticator app instead' }).count()), 'no app is offered to someone without one');
  await shot('02-challenge');

  // A device that cannot check who the person is: the prompt fails, and
  // the page says so and keeps the other ways.
  await phone.cdp.send('WebAuthn.setUserVerified', { authenticatorId: phone.authenticatorId, isUserVerified: false });
  await p.getByRole('button', { name: 'Use passkey' }).click();
  const alert = p.getByRole('alert');
  await alert.waitFor();
  const message = (await alert.textContent()).trim();
  check(/passkey/i.test(message) && /another way|Try again/.test(message), `a failed passkey says so ("${message}")`);
  check(p.url().endsWith('/login/mfa'), 'and stays on the step');
  await shot('03-challenge-error');

  // With the device checking again, the passkey signs in.
  await phone.cdp.send('WebAuthn.setUserVerified', { authenticatorId: phone.authenticatorId, isUserVerified: true });
  await p.getByRole('button', { name: 'Use passkey' }).click();
  await p.waitForURL('**/console'); await p.waitForLoadState('networkidle');
  check(true, 'the passkey signs in');

  // The Account page lists it; as the only way in, it cannot be removed.
  await p.goto(`${base}/account`); await p.waitForLoadState('networkidle');
  const passkeys = p.getByRole('list', { name: 'Your passkeys' });
  check(await passkeys.getByText('Work laptop').isVisible(), 'the Account page lists the passkey');
  check(/Last used/.test(await passkeys.textContent()), 'with when it was last used');
  check(!(await p.getByRole('button', { name: 'Remove passkey Work laptop' }).count()), 'the only way in has no Remove');
  await shot('05-account');

  // Another passkey from another device, once the re-entry has run out:
  // the password is asked for, then the passkey is added without asking
  // again. The phone's passkey is set aside, so the laptop answers.
  const saved = (await phone.cdp.send('WebAuthn.getCredentials', { authenticatorId: phone.authenticatorId })).credentials;
  await phone.cdp.send('WebAuthn.removeVirtualAuthenticator', { authenticatorId: phone.authenticatorId });
  const laptop = await addPhone(p);
  execFileSync('psql', [db, '-qc',
    `UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`]);
  await p.getByRole('button', { name: 'Add a passkey' }).click();
  check(await p.evaluate(() => document.activeElement?.id) === 'new-passkey-name', 'adding starts in the name field');
  await p.fill('#new-passkey-name', 'Laptop');
  await p.getByRole('button', { name: 'Add passkey', exact: true }).click();
  await p.getByRole('heading', { name: 'Enter your password to continue' }).waitFor();
  await p.fill('#reentry-password', password);
  await p.getByRole('button', { name: 'Continue' }).click();
  await p.getByText('Your passkey was added.').waitFor();
  check(await passkeys.getByText('Laptop', { exact: true }).isVisible(), 'after the password, the new passkey is listed');
  check(await p.getByRole('button', { name: 'Remove passkey Laptop' }).isVisible(), 'with two, each can be removed');
  await shot('06-account-two-passkeys');

  // An authenticator app, set up from the page.
  await p.getByRole('button', { name: 'Set up', exact: true }).click();
  await p.getByAltText('QR code for your authenticator app').waitFor();
  const secret = (await p.locator('code').first().textContent()).trim();
  await p.fill('#new-app-code', totp(secret));
  await p.getByRole('button', { name: 'Set up app' }).click();
  await p.getByText('Your authenticator app is set up.').waitFor();
  check(true, 'an app is set up from the Account page');

  // Removing a passkey asks first, in place.
  await p.getByRole('button', { name: 'Remove passkey Laptop' }).click();
  check(/no longer sign you in/.test(await p.locator('li', { hasText: 'Laptop' }).last().textContent()), 'removing says what it does');
  await shot('07-remove-passkey');
  await p.getByRole('button', { name: 'Remove passkey', exact: true }).click();
  await p.getByText('The passkey was removed. It no longer signs you in.').waitFor();
  check(!(await passkeys.getByText('Laptop', { exact: true }).count()), 'the removed passkey is gone');

  // And the app, which leaves the phone's passkey as the only way in.
  await p.getByRole('button', { name: 'Remove', exact: true }).click();
  await p.getByRole('button', { name: 'Remove app' }).click();
  await p.getByText('Your authenticator app was removed. Its codes no longer work.').waitFor();
  check(await p.getByRole('button', { name: 'Set up', exact: true }).isVisible(), 'the app can be set up again');
  check(!(await p.getByRole('button', { name: 'Remove passkey Work laptop' }).count()), 'the last way in has no Remove again');

  // The Account page on a phone.
  await p.setViewportSize({ width: 390, height: 844 });
  check(!(await p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)), 'the Account page fits a phone');
  await shot('08-account-phone');
  await p.setViewportSize({ width: 1440, height: 900 });

  // The phone's passkey back on its own device.
  await laptop.cdp.send('WebAuthn.removeVirtualAuthenticator', { authenticatorId: laptop.authenticatorId });
  phone = await addPhone(p);
  for (const credential of saved) {
    await phone.cdp.send('WebAuthn.addCredential', { authenticatorId: phone.authenticatorId, credential });
  }
  await p.getByRole('button', { name: 'Sign out' }).click(); await p.waitForURL(u => u.pathname === '/');

  // The keyboard path: Tab to the button, Enter.
  await passwordStep(p); await p.waitForURL('**/login/mfa'); await p.waitForLoadState('networkidle');
  for (let i = 0; i < 10; i += 1) {
    await p.keyboard.press('Tab');
    if (await p.evaluate(() => document.activeElement?.textContent?.includes('Use passkey'))) break;
  }
  check(await p.evaluate(() => document.activeElement?.textContent?.includes('Use passkey')), 'the passkey button is reached by Tab');
  await p.keyboard.press('Enter');
  await p.waitForURL('**/console'); await p.waitForLoadState('networkidle');
  check(true, 'and Enter signs in');
  await p.getByRole('button', { name: 'Sign out' }).click(); await p.waitForURL(u => u.pathname === '/');

  // Phone layout.
  await p.setViewportSize({ width: 390, height: 844 });
  await passwordStep(p); await p.waitForURL('**/login/mfa'); await p.waitForLoadState('networkidle');
  const overflow = await p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
  check(!overflow, 'the passkey step fits a phone');
  await shot('04-challenge-phone');

  check(errs.length === 0, `no page errors${errs.length ? `: ${errs.join(' | ')}` : ''}`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
