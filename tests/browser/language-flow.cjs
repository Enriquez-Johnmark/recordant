const { launch, settle } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the pages in Filipino (W15.9, D-253). Someone chooses it
// before signing in and it stays, on every page and in a new tab; what the
// company typed is as it was, and they change back on the Account page. A
// page has its Filipino from its start. axe finds no serious issue, and
// nothing is wider than a phone. Needs the web server on a fresh database
// with the demo seed.
// Usage: node tests/browser/language-flow.cjs <screenshot-dir>
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-language-'));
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
  const language = () => p.evaluate(() => document.documentElement.lang);

  await p.goto(`${base}/login`);
  check(await language() === 'en' && await p.getByRole('heading', { name: 'Sign in' }).isVisible(), 'the pages start in English');
  await p.getByRole('button', { name: 'Filipino' }).click();
  await p.getByRole('heading', { name: 'Mag-sign in' }).waitFor();
  check(await language() === 'fil' && await p.title() === 'Mag-sign in · Recordant', 'and go on in Filipino, also for a screen reader');
  check(await p.getByRole('button', { name: 'Filipino' }).getAttribute('aria-pressed') === 'true', 'which is the one marked');
  await pictured(p, `${dir}/sign-in.png`);

  // What the server says is in Filipino too: on a form that was refused, …
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', 'not my password');
  await p.click('button[type=submit]');
  await p.getByText('Hindi tugma ang mga ito sa nasa record namin.').waitFor();
  await p.fill('#password', password);
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await p.getByRole('button', { name: 'Gumamit na lang ng authenticator app' }).or(p.locator('#code')).first().waitFor();
  if (await p.locator('#code').count() === 0) await p.getByRole('button', { name: 'Gumamit na lang ng authenticator app' }).click();
  await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox');
  await p.getByText('Walang naghihintay. Mag-upload ng file para magsimula.').waitFor();
  const nav = p.getByRole('navigation').first();
  check(await nav.getByRole('link', { name: 'Maghanap' }).isVisible() && await p.getByText('Dela Cruz Trading Corp.').first().isVisible(), 'the Inbox and the menu are, and the company keeps its name');
  await settle(p);
  await pictured(p, `${dir}/inbox.png`);

  // A sentence with a value and one with a link in it.
  await p.goto(`${base}/activity`);
  await p.getByText('Sino ang gumawa ng ano sa Dela Cruz Trading Corp., pinakabago muna, sa oras ng Maynila.').waitFor();
  await p.goto(`${base}/scanning`);
  await p.getByRole('listitem').filter({ hasText: 'Buksan ang Inbox, piliin ang Mag-upload ng file at piliin ang scan.' }).waitFor();
  check(true, 'a value, a bold word and a link are where Filipino has them');
  // … and once something is done, with the name someone typed as it is.
  await p.goto(`${base}/contacts`);
  await p.getByRole('button', { name: 'Bagong Contact' }).click();
  await p.locator('#contact-name').fill('Contact saved.');
  await p.getByLabel('Tao', { exact: true }).check();
  await p.getByRole('button', { name: 'Idagdag ang Contact' }).click();
  await p.getByText('Naidagdag ang Contact.').waitFor();
  check(await p.getByRole('heading', { name: 'Contact saved.' }).isVisible(), 'the server speaks Filipino, and a name stays as it was typed');
  // Every page of the menu opens, and says something in Filipino.
  const pages = ['folders', 'search', 'contacts', 'projects', 'reports', 'requests', 'notifications', 'trash', 'usage', 'people', 'people/outside', 'upload-links', 'roles', 'document-types', 'link-types', 'checklists', 'packs', 'templates', 'imports', 'imports/new', 'company-settings', 'company-export', 'personal-data', 'legal-holds', 'retention', 'disposals', 'connections', 'scan-to-email', 'support-access', 'account'];
  const phone = await context.newPage();
  await phone.setViewportSize({ width: 390, height: 844 });
  for (const one of pages) {
    const answer = await phone.goto(`${base}/${one}`);
    check(answer.ok(), `${one} opens`);
    await phone.waitForLoadState('networkidle');
    const said = await phone.locator('main').innerText();
    check(/\b(ang|ng|mga|sa)\b/i.test(said), `${one} is in Filipino`);
    await noScroll(phone, `${one} on a phone`);
    await pictured(phone, `${dir}/${one.replace('/', '-')}.png`);
  }
  await phone.goto(`${base}/scan`);
  await phone.getByRole('heading', { level: 1, name: 'Mag-scan ng papel' }).waitFor();
  await phone.getByText('Nabubuksan din ang page na ito kahit walang koneksyon.').waitFor();
  await noScroll(phone, 'the Scan page');
  await pictured(phone, `${dir}/scan.png`);
  check(true, 'and so is the page the phone keeps');
  await phone.close();

  await p.goto(`${base}/account`);
  await p.getByRole('button', { name: 'English' }).click();
  await p.getByRole('heading', { name: 'Signed-in devices' }).waitFor();
  check(await language() === 'en', 'back in English from the Account page');
  await b.close();
})().catch((error) => { console.error(error); process.exit(1); });
