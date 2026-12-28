const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of signing in with a Google or Microsoft account (W15.8,
// D-221): the buttons on the sign-in page and where Google's leads, what
// someone reads who went back, the accounts on the Account page and taking
// one away, and an admin who requires them, whose colleague is then signed
// out and refused with a password. Google itself is not here: what a sign-in
// with it leaves behind is written with `psql`, and tests/single_sign_on.rs
// has the way there and back.
// Needs the web server on a fresh database with the demo seed, with clients
// of both (scripts/browser-flows.sh gives it made-up ones).
// Usage: node tests/browser/sign-in-accounts-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { accessible, pictured, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-accounts-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const asks = 'Dela Cruz Trading Corp. asks everyone to sign in with Google, with an account of delacruz.test.';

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

/** The same page on a phone, with nothing past its edge. */
async function onAPhone(p, name) {
  const size = p.viewportSize();
  await p.setViewportSize({ width: 390, height: 844 });
  check(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${name} fits a phone`);
  await pictured(p, path.join(dir, `${name}-phone.png`));
  await p.setViewportSize(size);
}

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
       SELECT 'Jose Reyes', 'jose@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Staff'
       WHERE u.email = 'jose@acme.test'`);

  const b = await launch();
  console.log('screenshots in', dir);
  const p = await b.newPage({ viewport: { width: 1280, height: 860 }, deviceScaleFactor: scale });

  // The sign-in page, and the way to Google.
  await p.goto(`${base}/login`);
  const google = p.getByRole('link', { name: 'Continue with Google' });
  await seen(google, 'the sign-in page offers Google');
  await seen(p.getByRole('link', { name: 'Continue with Microsoft' }), 'and Microsoft');
  await pictured(p, path.join(dir, '01-sign-in.png'));
  // Our own answer is read and Google is never asked: a browser follows it
  // past any stand-in given for the address there.
  let asked;
  await p.route('**/auth/google/redirect', async (route) => {
    const answer = await route.fetch({ maxRedirects: 0 });
    asked = new URL(answer.headers().location);
    await route.fulfill({ contentType: 'text/html', body: '<!doctype html><html lang="en"><title>Google</title><h1>Choose an account</h1></html>' });
  });
  await reach(p, google, 'Continue with Google');
  await p.keyboard.press('Enter');
  await p.getByRole('heading', { name: 'Choose an account' }).waitFor();
  check(asked.origin === 'https://accounts.google.com', 'the button leads to Google');
  check(asked.searchParams.get('redirect_uri') === `${base}/auth/google/callback`, 'Google is told where to send them back');
  check(asked.searchParams.get('prompt') === 'select_account', 'and to ask which account');

  // They press Cancel there.
  await p.goto(`${base}/auth/google/callback?error=access_denied&state=${encodeURIComponent(asked.searchParams.get('state'))}`);
  await p.waitForURL('**/login');
  await seen(p.getByRole('alert').getByText('That sign-in did not finish. Try again.'), 'someone who went back reads so');
  await pictured(p, path.join(dir, '02-went-back.png'));
  await onAPhone(p, '02-went-back');

  // The Account page: nothing while no account signs her in.
  await signIn(p, 'demo@acme.test');
  await p.goto(`${base}/account`);
  check(await p.getByRole('heading', { name: 'Google and Microsoft' }).count() === 0, 'nothing is said of accounts she has not used');
  sql(`INSERT INTO sign_in_accounts (user_id, provider, subject) SELECT id, one, one || '-1' FROM users, unnest(ARRAY['google', 'microsoft']) one WHERE email = 'demo@acme.test'`);
  await p.reload();
  await seen(p.getByRole('heading', { name: 'Google and Microsoft' }), 'the accounts that sign her in are listed');
  await pictured(p, path.join(dir, '03-account.png'));
  await onAPhone(p, '03-account');
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await p.getByRole('button', { name: 'Remove Microsoft' }).click();
  await p.getByRole('dialog').waitFor();
  await p.fill('#reentry-password', password); await p.keyboard.press('Enter');
  await p.locator('output', { hasText: 'That Microsoft account no longer signs you in.' }).waitFor();
  check(sql('SELECT string_agg(provider, \',\') FROM sign_in_accounts') === 'google', 'Microsoft is taken away, and Google stays');
  await seen(p.getByRole('button', { name: 'Remove Google' }), 'the page still lists Google');
  check(await p.getByRole('button', { name: 'Remove Microsoft' }).count() === 0, 'and no longer Microsoft');

  // Company settings: first sign in with it yourself.
  await p.goto(`${base}/company-settings`);
  await seen(p.getByText('first sign in with yours'), 'an admin with a password is told what to do first');
  await pictured(p, path.join(dir, '04-not-yet.png'));
  sql(`UPDATE sessions SET payload = jsonb_set(payload::jsonb, '{sign_in}', '{"with": {"provider": "google", "organisation": "delacruz.test"}}')::text
       WHERE user_id = (SELECT id FROM users WHERE email = 'demo@acme.test')`);
  await p.reload();
  const jose = await b.newPage({ viewport: { width: 1280, height: 860 }, deviceScaleFactor: scale });
  await signIn(jose, 'jose@acme.test');
  await seen(p.getByText('You can require a Google account of delacruz.test'), 'one who came with Google can require it');
  await pictured(p, path.join(dir, '05-can-require.png'));
  await p.getByRole('button', { name: 'Require Google of everyone' }).click();
  await p.locator('output', { hasText: 'Saved.' }).waitFor();
  await seen(p.getByText('Everyone who works here signs in with a Google account of delacruz.test'), 'it is required');
  await pictured(p, path.join(dir, '06-required.png'));
  await onAPhone(p, '06-required');

  // Jose, who came with a password, is out at his next click and stays out.
  await jose.getByRole('link', { name: 'Folders' }).click();
  await jose.waitForURL('**/login');
  await seen(jose.getByText(asks), 'he reads why');
  await jose.fill('#email', 'jose@acme.test'); await jose.fill('#password', password);
  await jose.click('button[type=submit]');
  await seen(jose.locator('#email-error, [role=alert]').getByText(asks).first(), 'his password is refused, with what to do instead');
  await pictured(jose, path.join(dir, '07-refused.png'));
  await onAPhone(jose, '07-refused');

  // The admin works on, and allows passwords again.
  await p.goto(`${base}/inbox`);
  await accessible(p, 'the Inbox of a company that requires it');
  await p.goto(`${base}/company-settings`);
  await p.getByRole('button', { name: 'Allow passwords again' }).click();
  await p.locator('output', { hasText: 'Saved.' }).waitFor();
  await jose.fill('#password', password); await jose.click('button[type=submit]');
  await jose.waitForURL('**/login/mfa');
  check(true, 'his password opens the next step again');
  await p.goto(`${base}/activity`);
  await seen(p.getByText('changed how everyone signs in').first(), 'the Activity log has both changes');

  await b.close();
})().catch((error) => { console.error(error.message); process.exit(1); });
