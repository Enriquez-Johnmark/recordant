const { launch, withTheApp, settle, browser } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of scanning with a phone (W15.5, D-252). On a phone someone
// opens Scan paper from the Inbox, photographs pages and sends them as one
// PDF. Without a connection the page opens again from the phone, keeps a new
// scan and sends it once there is one, from the page itself or from any other
// page of Recordant. The phone keeps nothing of the company but what was not
// sent, and someone else who signs in there is shown none of it. axe finds no
// serious issue. Needs the web server on a fresh database with the demo seed.
// Usage: node tests/browser/scan-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-scan-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const photos = ['invoice-photo', 'invoice-on-its-side', 'scan'].map((name) => path.join(__dirname, `../files/reading/${name}.jpg`));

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

function sql(query) { return execFileSync('psql', [db, '-At', '-c', query]).toString().trim(); }

(async () => {
  // Jose works for the same company, and borrows the phone.
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Jose Reyes', 'jose@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT r.company_id, u.id, r.id FROM users u, roles r WHERE u.email = 'jose@acme.test' AND r.name = 'Staff'
       AND r.company_id = (SELECT m.company_id FROM memberships m JOIN users d ON d.id = m.user_id WHERE d.email = 'demo@acme.test' LIMIT 1)`);
  const b = await launch({ expected: /Failed to load resource|ERR_INTERNET_DISCONNECTED|Load failed|access control/ });
  console.log('screenshots in', dir);
  const context = await b.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: scale, hasTouch: true });
  // As in a tab of Safari on an iPhone: it says so, and forgets after a week.
  await context.addInitScript(() => Object.defineProperty(navigator, 'standalone', { value: false }));
  // It does not say either which letters it had in its memory already.
  await context.addInitScript(() => {
    const all = performance.getEntriesByType.bind(performance);
    performance.getEntriesByType = (type) => all(type).filter(({ name }) => !name.endsWith('.woff2'));
  });
  // Firefox asks the person whether the site may keep things for good, and
  // nobody answers.
  await context.addInitScript(() => { if (navigator.storage) navigator.storage.persist = () => new Promise(() => {}); });
  const p = await context.newPage();
  await signIn(p, 'demo@acme.test');
  /**
   * Take the connection away, or give it back. The WebKit of these checks
   * then reads no files of its own either, which an iPhone does: there the
   * page alone gets no answers. What it asks for goes through the worker of
   * the Scan page, so it cannot be stopped from out here.
   */
  async function online(is) {
    await context.setOffline(!is);
    if (is) {
      await p.evaluate(() => {
        if (window.asked) window.fetch = window.asked;
        window.dispatchEvent(new Event('online'));
      });
      return;
    }
    if (await p.evaluate(() => new File(['a'], 'a').text().then(() => true, () => false))) return;
    console.log('without a connection this browser reads no files: the page alone gets no answers');
    await context.setOffline(false);
    await p.evaluate(() => {
      window.asked = window.fetch;
      window.fetch = () => Promise.reject(new TypeError('Load failed'));
      window.dispatchEvent(new Event('offline'));
    });
  }

  await p.getByRole('link', { name: 'Scan with this phone' }).click();
  await p.waitForURL('**/scan');
  await p.getByRole('heading', { level: 1, name: 'Scan paper' }).waitFor();
  await p.getByRole('banner').getByText('Dela Cruz Trading Corp.').waitFor();
  await p.getByText('This page also opens without a connection.').waitFor();
  check(true, 'the page says that it is kept');
  await noScroll(p, 'the empty page');
  await pictured(p, `${dir}/empty.png`);
  const kept = async () => p.evaluate(async () => {
    const all = [];
    for (const name of await caches.keys()) for (const { url } of await (await caches.open(name)).keys()) all.push(new URL(url).pathname);
    return all.toSorted();
  });
  const parts = await kept();
  check(parts.includes('/scan') && parts.some((one) => one.endsWith('.css')) && parts.some((one) => one.endsWith('.woff2')), 'the page, its style and its letters are kept');
  check(parts.every((one) => one === '/scan' || one.startsWith('/build/assets/')), 'nothing else is');

  const pages = p.getByRole('list', { name: 'Pages of this scan' }).getByRole('listitem');
  const photograph = async (files, count, how = 'Photograph the next page') => {
    await p.getByTestId(how).setInputFiles(files);
    const alert = p.getByRole('alert');
    await p.waitForFunction((n) => document.querySelector('[role=alert]') || document.querySelectorAll('ol[aria-label="Pages of this scan"] > li').length === n, count);
    check(!await alert.isVisible(), `the photos are taken: ${await alert.isVisible() ? await alert.textContent() : 'nothing is said of them'}`);
    await p.getByRole('button', { name: how === 'Photograph a page' ? 'Photograph the next page' : how }).and(p.locator(':enabled')).waitFor();
  };
  await photograph(photos[0], 1, 'Photograph a page');
  await photograph([photos[1], photos[2]], 3, 'Choose photos');
  await noScroll(p, 'a scan of three pages');
  await pictured(p, `${dir}/pages.png`);
  // A phone may close the page while its camera is open.
  await p.reload();
  await pages.nth(2).waitFor();
  check(true, 'the pages are there after the phone closed the page');
  await p.getByRole('button', { name: 'Remove page 3' }).click();
  await pages.nth(2).waitFor({ state: 'detached' });
  await p.getByLabel('Name (optional)').fill('Lease: Unit 4B');
  await p.getByRole('button', { name: 'Send · 2 pages' }).click();
  await p.getByRole('heading', { name: 'Sent' }).waitFor();
  check(await p.getByText('Lease Unit 4B.pdf').isVisible(), 'it is sent under the name typed');
  check(await pages.count() === 0, 'its pages are gone from the phone');
  await noScroll(p, 'a scan that was sent');
  await pictured(p, `${dir}/sent.png`);
  check(sql("SELECT filename || ' ' || mime_type FROM uploads") === 'Lease Unit 4B.pdf application/pdf', 'one PDF arrived');

  await p.getByTestId('Photograph a page').setInputFiles(path.join(__dirname, '../files/splitting/batch.pdf'));
  await p.getByRole('alert').getByText('batch.pdf is not a photo this phone can read.').waitFor();
  check(true, 'what is no photo is refused, with its name');

  // Without a connection.
  await online(false);
  await p.getByText('No connection. Go on scanning').waitFor();
  if (browser === 'chromium') {
    // The others take it that whoever has no connection has no page either.
    await p.reload();
    await p.getByText('No connection. Go on scanning').waitFor();
    check(await p.getByRole('banner').getByText('Dela Cruz Trading Corp.').isVisible(), 'the page opens without a connection, for the same person');
    await p.goto(`${base}/inbox`).catch(() => {});
    await p.waitForURL('**/scan');
    await p.getByRole('heading', { level: 1, name: 'Scan paper' }).waitFor();
    check(true, 'and any other page leads to it');
  }
  await photograph(photos[0], 1, 'Photograph a page');
  await p.getByLabel('Name (optional)').fill('Permit');
  await p.getByRole('button', { name: 'Keep and send later · 1 page' }).click();
  await p.getByRole('heading', { name: 'Only on this phone' }).waitFor();
  await p.getByText('Permit.pdf').waitFor();
  await p.getByText('Waiting for the connection').waitFor();
  check(await p.getByText('This iPhone may delete them after 7 days.').isVisible(), 'an iPhone that may forget them is told of the home screen');
  await p.getByTestId('Send a PDF or file').setInputFiles(path.join(__dirname, '../files/splitting/batch.pdf'));
  await p.getByText('batch.pdf').waitFor();
  await noScroll(p, 'scans that wait');
  await pictured(p, `${dir}/waiting.png`);
  await p.getByRole('button', { name: 'Delete batch.pdf' }).click();
  await p.getByText('Delete it from this phone? It was not sent.').waitFor();
  await p.getByRole('button', { name: 'Delete', exact: true }).click();
  await p.getByText('batch.pdf').waitFor({ state: 'detached' });
  check(sql('SELECT count(*) FROM uploads') === '1', 'nothing was sent meanwhile');

  await online(true);
  // The one before may still stand under Sent.
  await p.getByText('Only on this phone').waitFor({ state: 'detached' });
  await p.getByRole('heading', { name: 'Sent' }).waitFor();
  check(await p.getByText('Permit.pdf').isVisible() && await p.getByText('Only on this phone').count() === 0, 'it goes by itself once there is a connection');
  check(sql("SELECT count(*) FROM uploads WHERE filename = 'Permit.pdf'") === '1', 'once');

  // Closed before there was one: the next page of Recordant sends it.
  await online(false);
  await p.getByText('No connection. Go on scanning').waitFor();
  await photograph(photos[0], 1, 'Photograph a page');
  await p.getByLabel('Name (optional)').fill('Waybill');
  await p.getByRole('button', { name: 'Keep and send later · 1 page' }).click();
  await p.getByText('Waybill.pdf').waitFor();
  await p.goto('about:blank');
  await online(true);
  await p.goto(`${base}/folders`);
  await p.getByRole('region', { name: 'Uploads' }).getByText('1 file sent').waitFor();
  check(sql("SELECT count(*) FROM uploads WHERE filename = 'Waybill.pdf'") === '1', 'Recordant sends it from any page');
  await settle(p);

  // Someone else signs in on the same phone.
  await p.goto(`${base}/scan`);
  await photograph(photos[0], 1, 'Photograph a page');
  await p.goto(`${base}/inbox`);
  await p.getByRole('button', { name: 'Menu' }).click();
  await p.getByRole('button', { name: 'Sign out' }).click();
  await p.waitForURL(`${base}/`);
  await p.goto(`${base}/scan`);
  await p.getByText('Sign in first, so that your scans go to the right company.').waitFor();
  check(await pages.count() === 0 && await p.getByRole('button', { name: /Photograph/ }).count() === 0, 'signed out, the phone shows nothing of anyone');
  await noScroll(p, 'the page for nobody');
  await pictured(p, `${dir}/signed-out.png`);
  await signIn(p, 'jose@acme.test');
  await p.goto(`${base}/scan`);
  // His own page alone, beside the other's that is still on the phone.
  await photograph(photos[1], 1, 'Photograph a page');
  check(true, 'and Jose is shown nothing but his own');
  await b.close();
})().catch((error) => { console.error(error); process.exit(1); });
