const { chromium } = require('playwright');
// Browser check of passkeys (W1.6, D-144), with Chrome's virtual
// authenticator in place of a phone: the first sign-in offers a passkey
// first and adds one under the name given; the next sign-in asks for it and
// signs in with it; a passkey prompt that fails says so and leaves the other
// ways in; and the phone layout of both pages. Run by hand, like the other
// checks (see README).
// Needs a fresh database with one staff account (as console-flow.cjs), and
// the server on http://localhost:8000 with APP_URL set to that address:
// passkeys belong to a domain name, never an IP address.
// Usage: node tests/browser/passkey-flow.cjs <screenshot-dir>
const fs = require('fs');
const os = require('os');
const path = require('path');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-passkey-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://localhost:8000';
const email = 'ops@recordant.test';
const password = 'correct horse battery';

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
  const phone = await addPhone(p);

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
