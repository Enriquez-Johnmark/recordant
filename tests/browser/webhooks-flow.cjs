const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of webhooks (W15.2, D-241): Demo has the accounting system
// told of what happens to Contacts, sees the secret once, and sends a test.
// The software, a server of this check, finds each message signed with that
// secret; it is told of a new Contact by its id. When it takes nothing the
// page says so, and Demo stops it.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/webhooks-flow.cjs <screenshot-dir>
const { execFile, execFileSync } = require('child_process');
const fs = require('fs');
const http = require('http');
const os = require('os');
const path = require('path');
const { promisify } = require('util');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-webhooks-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const app = process.env.APP || 'target/debug/recordant';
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
// Not in one go: the software below has to answer meanwhile.
const sendDue = () => promisify(execFile)(app, ['webhooks:send'], { env: { ...process.env, DATABASE_URL: db } });

(async () => {
  // The other software.
  const got = [];
  let answer = 204;
  const software = http.createServer((request, response) => {
    const parts = [];
    request.on('data', part => parts.push(part));
    request.on('end', () => { got.push({ headers: request.headers, body: Buffer.concat(parts) }); response.writeHead(answer).end(); });
  });
  await new Promise(resolve => software.listen(0, '127.0.0.1', resolve));
  const address = `http://127.0.0.1:${software.address().port}/recordant`;

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  const p = await (await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale })).newPage();
  p.on('pageerror', e => errs.push(e.message));
  p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
  await p.goto(`${base}/login`);
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', password);
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
  const shot = name => pictured(p, `${dir}/${name}.png`);
  const wide = () => p.setViewportSize({ width: 1440, height: 900 });
  const phone = () => p.setViewportSize({ width: 390, height: 844 });
  const focused = () => p.evaluate(() => document.activeElement?.textContent?.trim());

  // 1. A connection, and where its software is told.
  await p.goto(`${base}/connections`);
  await p.getByRole('button', { name: 'New connection' }).click();
  await p.getByLabel('Name').fill('Accounting system');
  await p.getByRole('button', { name: 'Make the key' }).click();
  await p.getByRole('heading', { name: 'Copy the key now' }).waitFor();
  const key = (await p.locator('[data-new-key]').textContent()).trim();
  await p.waitForTimeout(200);
  check(await focused() === 'Copy the key now', 'the new key has the focus');
  await p.getByRole('button', { name: 'Tell it of changes: Accounting system' }).click();
  const form = p.getByRole('region', { name: 'What Accounting system is told' });
  await form.getByRole('button', { name: 'Save' }).click();
  await form.getByText('Give the address the software listens on.').waitFor();
  check(await form.getByText('Choose at least one thing it is told of.').isVisible(), 'it says what is missing');
  await form.getByLabel('Address the software listens on').fill(address);
  const contacts = form.getByRole('group', { name: 'Contacts' });
  await contacts.getByLabel('Added').check();
  await contacts.getByLabel('Changed').check();
  await shot('01-form');
  await phone(); await noScroll(p, 'the form'); await shot('02-form-phone'); await wide();
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0')`);
  await form.getByRole('button', { name: 'Save' }).click();
  await p.fill('#reentry-password', password);
  await p.getByRole('button', { name: 'Continue' }).click();
  await p.getByRole('heading', { name: 'Copy the secret now' }).waitFor();
  const secret = (await p.locator('[data-new-key]').textContent()).trim();
  check(/^whsec_[A-Za-z0-9+/=]{40,}$/.test(secret), 'the secret is shown');
  await p.waitForTimeout(200);
  check(await focused() === 'Copy the secret now', 'and has the focus');
  check(await p.getByText(`Told of 2 kinds of changes at ${address}`).isVisible(), 'the list says where it is told');
  await shot('03-secret');
  await phone(); await noScroll(p, 'the secret'); await shot('04-secret-phone'); await wide();

  // 2. A test, and then something that happens.
  const signed = ({ headers, body }) => headers['webhook-signature'] === `v1,${crypto.createHmac('sha256', Buffer.from(secret.slice(6), 'base64')).update(`${headers['webhook-id']}.${headers['webhook-timestamp']}.`).update(body).digest('base64')}`;
  await p.getByRole('button', { name: 'What it is told: Accounting system' }).click();
  await shot('05-change');
  await form.getByRole('button', { name: 'Send a test' }).click();
  await p.getByText('The software took the test message.').waitFor();
  check(got.length === 1 && signed(got[0]) && JSON.parse(got[0].body).type === 'webhook.test', 'a test arrives, signed');
  const id = sql(`SELECT count(*) FROM webhook_events`);
  check(id === '0', 'nothing waits yet');
  await p.goto(`${base}/contacts`);
  await p.getByRole('button', { name: 'New Contact' }).click();
  await p.locator('#contact-name').fill('Santos Hardware');
  await p.getByRole('radio', { name: 'Organisation' }).check();
  await p.getByRole('button', { name: 'Add Contact' }).click();
  await p.waitForURL(/contacts\/[0-9A-Z]{26}$/);
  await sendDue();
  const told = JSON.parse(got[1].body);
  check(told.type === 'contact.added' && told.data.contact === p.url().split('/').at(-1), 'it is told of the new Contact');
  check(signed(got[1]) && !got[1].body.includes('Santos'), 'signed, and without its name');

  // 3. It takes nothing for a while.
  answer = 500;
  sql(`UPDATE webhook_events SET sent_at = NULL, next_at = now()`);
  await sendDue();
  await p.goto(`${base}/connections`);
  await p.getByText('it answered with error 500').waitFor();
  check(true, 'the page says that nothing gets through');
  await shot('06-failing');
  await phone(); await noScroll(p, 'the list'); await shot('07-failing-phone'); await wide();

  // 4. No more.
  await p.getByRole('button', { name: 'What it is told: Accounting system' }).click();
  await form.getByRole('button', { name: 'Stop telling it: Accounting system' }).click();
  await p.getByText('Removed. The software is told of nothing more.').waitFor();
  check(await p.getByText(/kinds? of changes? at/).count() === 0, 'it is told no more');
  check((await fetch(`${base}/api/v1/me`, { headers: { authorization: `Bearer ${key}` } })).status === 200, 'its key still works');
  await p.goto(`${base}/activity`);
  await p.getByText('stopped telling the connection “Accounting system” of changes').first().waitFor();
  await shot('08-activity');

  // 5. How to check a message, for whoever writes the software.
  await p.goto(`${base}/api-reference#Messages`);
  await p.getByRole('heading', { name: 'Messages' }).waitFor();
  await shot('09-reference');
  await phone(); await noScroll(p, 'the description'); await shot('10-reference-phone');

  check(errs.length === 0, `no errors on the pages ${errs.join('; ')}`);
  await b.close();
  software.close();
})().catch(e => { console.error(e); process.exit(1); });
