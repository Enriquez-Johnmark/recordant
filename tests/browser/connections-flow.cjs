const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of connections (W15.1, D-240): Demo makes a key for the
// accounting system after giving the password, sees it once, and the software
// adds a Contact with it, which the Activity log says; Demo ends it and it
// stops. Someone who is no admin, whose role may connect software, has the
// page too, with their own. Then the public page that describes the API.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/connections-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-connections-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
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

const company = '01KC0000000000000000DEM001';
const role = '01KC00000000000000000RCN01';

(async () => {
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Paz Reyes', 'paz@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'`);
  sql(`INSERT INTO roles (company_id, id, name, abilities) VALUES ('${company}', '${role}', 'Bookkeeping', ARRAY['use', 'connect'])`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id) SELECT '${company}', id, '${role}' FROM users WHERE email = 'paz@acme.test'`);

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function signIn(email) {
    const context = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
    const p = await context.newPage();
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
    await p.goto(`${base}/login`);
    await p.fill('#email', email); await p.fill('#password', password);
    await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
    await withTheApp(p);
    await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
    await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
    await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
    return p;
  }
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);
  const wide = p => p.setViewportSize({ width: 1440, height: 900 });
  const phone = p => p.setViewportSize({ width: 390, height: 844 });
  const ask = (key, what, body) => fetch(`${base}/api/v1${what}`, {
    method: body ? 'POST' : 'GET',
    headers: { authorization: `Bearer ${key}`, ...(body && { 'content-type': 'application/json' }) },
    ...(body && { body: JSON.stringify(body) }),
  });

  // 1. Demo makes one.
  const demo = await signIn('demo@acme.test');
  await demo.goto(`${base}/company-settings`);
  await demo.getByRole('link', { name: 'Connections' }).click(); await demo.waitForURL('**/connections');
  check(await demo.getByText('No software is connected.').isVisible(), 'there is none yet');
  await shot(demo, '01-none');
  await demo.getByRole('button', { name: 'New connection' }).click();
  const form = demo.getByRole('region', { name: 'New connection' });
  await form.getByLabel('Read', { exact: true }).uncheck();
  await form.getByRole('button', { name: 'Make the key' }).click();
  await form.getByText('Name the software that will use the key.').waitFor();
  check(await form.getByText('Choose at least one thing it can do.').isVisible(), 'it says what is missing');
  await form.getByLabel('Name').fill('Accounting system');
  await form.getByLabel('Read', { exact: true }).check();
  await form.getByLabel('Add and change records').check();
  await shot(demo, '02-form');
  await phone(demo); await noScroll(demo, 'the form'); await shot(demo, '03-form-phone'); await wide(demo);
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0')`);
  await form.getByRole('button', { name: 'Make the key' }).click();
  await demo.fill('#reentry-password', password);
  await demo.getByRole('button', { name: 'Continue' }).click();
  await demo.getByRole('heading', { name: 'Copy the key now' }).waitFor();
  const key = (await demo.locator('[data-new-key]').textContent()).trim();
  check(/^rcd_[A-Za-z0-9]{40}$/.test(key), 'the key is shown');
  check(await demo.getByText('Can read and add and change records.').isVisible(), 'with what it can do');
  // The picture must not hold a key that works anywhere, so it is a new one each time.
  await shot(demo, '04-key');
  await phone(demo); await noScroll(demo, 'the key'); await shot(demo, '05-key-phone'); await wide(demo);
  await demo.reload(); await demo.waitForLoadState('networkidle');
  check(await demo.getByText('Copy the key now').count() === 0, 'and once only');

  // 2. The software works with it.
  const me = await ask(key, '/me');
  check(me.status === 200 && (await me.json()).data.connection === 'Accounting system', 'the key works');
  const added = await ask(key, '/contacts', { name: 'Santos Hardware', kind: 'organisation', supplier: true });
  check(added.status === 201, 'the software adds a Contact');
  check((await ask(key, '/uploads', { filename: 'a.pdf', mime_type: 'application/pdf', size: 9 })).status === 403, 'and sends no file, which it was not allowed');
  await demo.goto(`${base}/activity`);
  await demo.getByText('Through the connection “Accounting system”').first().waitFor();
  check(true, 'the Activity log says how it came');
  await shot(demo, '06-activity');

  // 3. Somebody else has the page for their own.
  const paz = await signIn('paz@acme.test');
  await paz.getByRole('link', { name: 'Connections' }).click(); await paz.waitForURL('**/connections');
  check(await paz.getByRole('heading', { name: 'Your connections' }).isVisible(), 'someone whose role may connect has the page');
  check(await paz.getByText('Accounting system').count() === 0, 'and not what others made');
  await paz.getByRole('button', { name: 'New connection' }).click();
  check(await paz.getByLabel('Download files').count() === 0, 'a role without downloads is offered none');
  await shot(paz, '07-their-own');

  // 4. Demo ends it.
  await demo.goto(`${base}/connections`);
  await demo.getByText('Last used').waitFor();
  await demo.getByRole('button', { name: 'End Accounting system' }).click();
  await shot(demo, '08-ending');
  await demo.getByRole('button', { name: 'Keep' }).click();
  await demo.getByRole('button', { name: 'End Accounting system' }).click();
  await demo.getByRole('button', { name: 'End it' }).click();
  await demo.getByText('Connection ended. Its key no longer works.').waitFor();
  check((await ask(key, '/me')).status === 401, 'its key stops');
  await shot(demo, '09-ended');
  await phone(demo); await demo.reload(); await demo.waitForLoadState('networkidle');
  await noScroll(demo, 'the list');
  const tab = await demo.getByRole('link', { name: 'Connections' }).boundingBox();
  check(tab.x >= 0 && tab.x + tab.width <= 390, 'the tab of the page is in sight on a phone');
  await shot(demo, '10-ended-phone');

  // 5. The description, for someone who is not signed in.
  const anyone = await (await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale })).newPage();
  anyone.on('pageerror', e => errs.push(e.message));
  await anyone.goto(`${base}/api-reference`);
  await anyone.getByRole('heading', { name: 'Recordant API' }).waitFor();
  check(await anyone.getByText('/api/v1/folders/{folder}/documents').isVisible(), 'the description is there for anyone');
  await shot(anyone, '11-reference');
  await phone(anyone); await noScroll(anyone, 'the description'); await shot(anyone, '12-reference-phone');

  check(errs.length === 0, `no errors on the pages ${errs.join('; ')}`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
