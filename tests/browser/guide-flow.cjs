const { launch, settle, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the guide for the people who use Recordant (W8.8, D-260).
// Someone who cannot sign in opens it from the sign-in page with the keyboard
// alone; every page of it opens on a phone; someone at work opens it beside
// their page, which stays as it is, also from the menu of a phone. Its
// frame can be in Filipino, and its texts are English and say so. axe finds
// no serious issue, and nothing is wider than a phone. Needs the web server
// on a fresh database with the demo seed.
// Usage: node tests/browser/guide-flow.cjs <screenshot-dir>
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-guide-'));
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

(async () => {
  const b = await launch();
  console.log('screenshots in', dir);
  const context = await b.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: scale });
  const p = await context.newPage();

  // Before signing in, with the keyboard alone.
  await p.goto(`${base}/login`);
  await p.fill('#email', 'demo@acme.test');
  await p.evaluate(() => document.activeElement.blur());
  await reach(p, p.getByRole('link', { name: 'Guide' }), 'the guide from the sign-in page');
  let [guide] = await Promise.all([context.waitForEvent('page'), p.keyboard.press('Enter')]);
  await guide.getByRole('heading', { level: 1, name: 'Guide' }).waitFor();
  check(await p.locator('#email').inputValue() === 'demo@acme.test', 'it opens beside what someone was doing');
  await pictured(guide, `${dir}/contents.png`);
  await reach(guide, guide.getByRole('link', { name: 'Sign in', exact: true }), 'a page of the guide');
  await guide.keyboard.press('Enter');
  await guide.getByRole('heading', { level: 1, name: 'Sign in' }).waitFor();
  check(new URL(guide.url()).pathname === '/guide/first-steps/sign-in' && await guide.title() === 'Sign in · Recordant', 'each page has an address of its own');
  check(await guide.getByRole('navigation', { name: 'Guide' }).locator('[aria-current=page]').innerText() === 'Sign in', 'the list beside it marks the page');
  check(await guide.locator('article ol > li').count() > 3 && await guide.locator('article ol ul > li').count() > 1, 'its steps are a list, with the choices of a step inside it');
  check(!/\*\*|\]\(/.test(await guide.locator('article').innerText()), 'and none of it is left as it was typed');
  await pictured(guide, `${dir}/page.png`);
  await guide.locator('article').getByRole('link', { name: 'When someone leaves or loses their phone' }).click();
  await guide.waitForURL('**/guide/first-steps/when-someone-leaves');
  await guide.getByRole('main').getByRole('link', { name: 'Send files' }).click();
  await guide.waitForURL('**/guide/daily-work/send-files');
  check(true, 'a link in a page leads to another, and each page to the next');

  // Every page, on a phone.
  await guide.goto(`${base}/guide`);
  const addresses = await guide.getByRole('main').getByRole('listitem').getByRole('link').evaluateAll((links) => links.map((link) => link.getAttribute('href')));
  check(addresses.length > 15, `${addresses.length} pages are listed`);
  await guide.setViewportSize({ width: 390, height: 844 });
  await noScroll(guide, 'the contents on a phone');
  for (const address of addresses) {
    const answer = await guide.goto(`${base}${address}`);
    await guide.locator('article h1').waitFor();
    check(answer.ok(), `${address} opens`);
    await noScroll(guide, `${address} on a phone`);
    await pictured(guide, `${dir}/phone${address.replaceAll('/', '-')}.png`);
  }
  await guide.getByRole('link', { name: 'All pages' }).click();
  await guide.waitForURL('**/guide');
  check(true, 'and leads back to all of them');
  await guide.close();

  // In Filipino its frame is, and a screen reader is told that the text is not.
  await p.getByRole('button', { name: 'Filipino' }).click();
  await p.getByRole('heading', { name: 'Mag-sign in' }).waitFor();
  await p.goto(`${base}/guide/daily-work/send-files`);
  await p.getByRole('navigation', { name: 'Gabay' }).waitFor();
  check(await p.evaluate(() => document.documentElement.lang) === 'fil' && await p.locator('article').getAttribute('lang') === 'en', 'in Filipino the frame is, and its text says that it is English');
  await p.goto(`${base}/login`);
  await p.getByRole('button', { name: 'English' }).click();
  // Exactly this: “Mag-sign in” has it too.
  await p.getByRole('heading', { name: 'Sign in', exact: true }).waitFor();
  await settle(p);

  // At work: beside the page, which stays.
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', password);
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox');
  await p.goto(`${base}/contacts`);
  await p.getByRole('button', { name: 'New Contact' }).click();
  await p.locator('#contact-name').fill('Tahanan Supplies');
  [guide] = await Promise.all([context.waitForEvent('page'), p.getByRole('link', { name: 'Guide' }).click()]);
  await guide.getByRole('heading', { level: 1, name: 'Guide' }).waitFor();
  check(await p.locator('#contact-name').inputValue() === 'Tahanan Supplies', 'what someone was typing is still there');
  check(!(await guide.locator('body').innerText()).includes('Dela Cruz'), 'and the guide names no company');
  await guide.close();
  await p.setViewportSize({ width: 390, height: 844 });
  await p.goto(`${base}/folders`);
  await p.getByRole('button', { name: 'Menu' }).click();
  await pictured(p, `${dir}/menu.png`);
  [guide] = await Promise.all([context.waitForEvent('page'), p.getByRole('dialog').getByRole('link', { name: 'Guide' }).click()]);
  await guide.getByRole('heading', { level: 1, name: 'Guide' }).waitFor();
  check(true, 'it is in the menu of a phone too');
  await b.close();
})().catch((error) => { console.error(error); process.exit(1); });
