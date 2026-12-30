const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of a company that leaves (W7.3, D-200): our staff end its
// contract in the console, its people see on every page until when they can
// read, and are told why nothing can be changed; it is undone and ended
// again; and once it is deleted, the console keeps its name and the day.
// Needs the web server on a fresh database with the demo seed (README); the
// check moves the end of the contract back with `psql`, as 30 days would,
// and then runs `company:delete` with the worker's settings.
// Usage: node tests/browser/leaving-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-leaving-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const root = path.resolve(__dirname, '../..');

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

/** A command for whoever operates the servers: the worker's settings, with the web app's database login. */
function operate(...args) {
  const settings = {};
  for (const line of fs.readFileSync(path.join(root, '.env.worker'), 'utf8').split('\n')) {
    const found = /^([A-Z_]+)=(.*)$/.exec(line);
    if (found) settings[found[1]] = found[2].replace(/^"(.*)"$/, '$1');
  }
  const env = { PATH: process.env.PATH, HOME: process.env.HOME, ...settings, DATABASE_URL: db };
  return execFileSync(path.join(root, 'target/debug/recordant'), args, { env, cwd: os.tmpdir() }).toString();
}

(async () => {
  const company = sql(`SELECT company_id FROM memberships m JOIN users u ON u.id = m.user_id WHERE u.email = 'demo@acme.test'`);
  const name = sql(`SELECT name FROM companies WHERE id = '${company}'`);

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function signIn(email, lands) {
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
    await p.waitForURL(`**${lands}`); await p.waitForLoadState('networkidle');
    return p;
  }
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);
  const banner = p => p.getByText(/has ended\. Its records can be read and downloaded until/);

  const demo = await signIn('demo@acme.test', '/inbox');
  check(await banner(demo).count() === 0, 'nothing is said while the contract runs');

  // 1. Ending it asks first.
  const staff = await signIn('ops@recordant.test', '/console');
  // For someone who asked for less movement, the dialog is there at once.
  await staff.emulateMedia({ reducedMotion: 'reduce' });
  await staff.evaluate(() => document.addEventListener('animationstart', () => { window.moved = true; }, true));
  await staff.getByRole('button', { name: `End contract of ${name}` }).click();
  await staff.getByRole('heading', { name: `End the contract of ${name}?` }).waitFor(); await staff.waitForTimeout(400);
  check(await staff.evaluate(() => window.moved === undefined), 'nothing moves for someone who asked for less movement');
  await shot(staff, '01-end-dialog');
  await staff.getByRole('button', { name: 'Keep the contract' }).click();
  await staff.getByRole('dialog').waitFor({ state: 'detached' });
  check(sql(`SELECT leaving_at IS NULL FROM companies WHERE id = '${company}'`) === 't', 'keeping the contract changes nothing');
  const end = async () => {
    await staff.getByRole('button', { name: `End contract of ${name}` }).click();
    await staff.getByRole('dialog').getByRole('button', { name: 'End contract' }).click();
    await staff.getByText('The contract has ended.', { exact: false }).waitFor();
    await staff.getByRole('dialog').waitFor({ state: 'detached' });
  };
  await end();
  check(await staff.getByText(/1 leaving/).isVisible() && await staff.getByText(/^readable until /).isVisible(), 'the console says it is leaving, and until when it can be read');
  await shot(staff, '02-leaving');

  // 2. Its people see it on every page, and are told why nothing changes.
  await demo.goto(`${base}/inbox`); await banner(demo).waitFor();
  check(await demo.evaluate(() => document.documentElement.scrollHeight <= window.innerHeight), 'the Inbox still fits the window under the notice');
  await shot(demo, '03-inbox');
  await demo.goto(`${base}/contacts`); await banner(demo).waitFor(); await demo.waitForLoadState('networkidle');
  await shot(demo, '04-contacts');
  const before = sql(`SELECT count(*) FROM folders WHERE company_id = '${company}'`);
  await demo.goto(`${base}/folders`); await banner(demo).waitFor(); await demo.waitForLoadState('networkidle');
  await demo.getByRole('button', { name: 'New Folder' }).click();
  await demo.getByLabel('Name', { exact: true }).fill('Leases 2027');
  await demo.getByRole('button', { name: 'Create Folder' }).click();
  await demo.getByText(/Your company is leaving Recordant/).waitFor();
  check(await demo.getByLabel('Name', { exact: true }).inputValue() === 'Leases 2027', 'what was typed stays');
  check(sql(`SELECT count(*) FROM folders WHERE company_id = '${company}'`) === before, 'a change is refused, and says why');
  await demo.waitForTimeout(500); await shot(demo, '05-refused');
  await demo.setViewportSize({ width: 390, height: 844 });
  await demo.goto(`${base}/folders`); await banner(demo).waitFor(); await demo.waitForLoadState('networkidle');
  await noScroll(demo, 'the Folders page');
  await shot(demo, '06-phone-folders');
  await demo.goto(`${base}/inbox`); await banner(demo).waitFor(); await demo.waitForLoadState('networkidle');
  await shot(demo, '07-phone-inbox');

  // 3. Undone, and ended again.
  await staff.getByRole('button', { name: `Continue contract of ${name}` }).click();
  await staff.getByText('The contract goes on.', { exact: false }).waitFor();
  await demo.reload(); await demo.waitForLoadState('networkidle');
  check(await banner(demo).count() === 0, 'its people work as before once it is undone');
  await end();

  // 4. Deleted after its 30 days: the console keeps the name and the day.
  sql(`UPDATE companies SET leaving_at = now() - interval '31 days' WHERE id = '${company}'`);
  const certificate = path.join(dir, 'certificate.txt');
  fs.rmSync(certificate, { force: true });
  operate('company:delete', company, name, certificate, '--without-export');
  check(fs.readFileSync(certificate, 'utf8').includes(name), 'the certificate names the company');
  await staff.reload(); await staff.waitForLoadState('networkidle');
  const row = staff.getByRole('row').filter({ hasText: name });
  check(await row.getByText('Deleted', { exact: true }).isVisible() && await row.getByRole('button').count() === 0, 'a deleted company keeps its row, with nothing left to do');
  await shot(staff, '08-deleted');
  await staff.setViewportSize({ width: 390, height: 844 });
  await noScroll(staff, 'the console');
  await shot(staff, '09-phone-console');
  await demo.goto(`${base}/inbox`); await demo.waitForLoadState('networkidle');
  check(demo.url().endsWith('/login'), 'nobody of the company is signed in any more');

  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
