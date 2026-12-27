const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the scanner guide (W3.9, D-195). Someone at the Inbox
// finds "How to scan paper" with the keyboard alone, reads it on a computer
// and on a phone, and comes back to the Inbox from its last step. axe finds
// no serious issue. Needs the web server on a fresh database with the demo
// seed.
// Usage: node tests/browser/scanning-flow.cjs <screenshot-dir>
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-scanning-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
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
  const b = await launch();
  console.log('screenshots in', dir);
  const p = await (await b.newContext({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: scale })).newPage();
  await signIn(p, 'demo@acme.test');

  const guide = p.getByRole('link', { name: 'How to scan paper' });
  await reach(p, guide, 'the guide');
  await p.keyboard.press('Enter');
  await p.waitForURL('**/scanning');
  await p.getByRole('heading', { level: 1, name: 'How to scan paper' }).waitFor();
  for (const part of ['Every scan', 'iPhone or iPad', 'Android phone', 'Scanner with Windows', 'Scanner with a Mac', 'Then, in Recordant']) {
    check(await p.getByRole('heading', { level: 2, name: part, exact: true }).isVisible(), `the guide has "${part}"`);
  }
  check(await p.getByRole('navigation').getByRole('link', { name: 'Inbox' }).getAttribute('aria-current') === 'page', 'the guide belongs to the Inbox');
  await noScroll(p, 'the guide');
  await pictured(p, `${dir}/guide.png`);
  await p.setViewportSize({ width: 390, height: 844 });
  await noScroll(p, 'the guide on a phone');
  await pictured(p, `${dir}/guide-phone.png`);

  await p.getByRole('main').getByRole('link', { name: 'Inbox' }).click();
  await p.waitForURL('**/inbox');
  await guide.waitFor();
  await noScroll(p, 'the Inbox on a phone');
  await pictured(p, `${dir}/inbox-phone.png`);

  await b.close();
})().catch((e) => { console.error(e); process.exit(1); });
