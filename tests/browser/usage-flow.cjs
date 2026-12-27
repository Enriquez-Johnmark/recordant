const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of what a company uses (W7.2, D-207): its admin's Usage page
// before anything was read and with a year of months, and the same numbers in
// our staff's console, on a desktop and a phone.
// Needs the web server on a fresh database with the demo seed and one staff
// account, as scripts/browser-flows.sh makes them.
// Usage: node tests/browser/usage-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-usage-'));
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

(async () => {
  const company = sql(`SELECT company_id FROM memberships m JOIN users u ON u.id = m.user_id WHERE u.email = 'demo@acme.test'`);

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

  const demo = await signIn('demo@acme.test', '/inbox');
  await demo.getByRole('link', { name: 'Usage', exact: true }).click(); await demo.waitForURL('**/usage');
  check(await demo.getByRole('link', { name: 'Usage', exact: true }).getAttribute('aria-current') === 'page', 'the menu shows where this is');
  const pages = demo.getByRole('region', { name: 'Pages read from scans' });
  check(await pages.getByRole('row').count() === 2, 'before anything is read this month stands alone');
  await shot(demo, '01-new');

  sql(`INSERT INTO pages_read (company_id, month, pages)
       SELECT '${company}', (date_trunc('month', now() AT TIME ZONE 'Asia/Manila') - make_interval(months => n))::date, 1240 + 311 * n
       FROM generate_series(0, 13) n WHERE n NOT IN (3, 4)`);
  await demo.reload();
  check(await pages.getByRole('row').count() === 13, 'a year of months is listed');
  check(await pages.getByRole('row', { name: /, so far 1,240$/ }).isVisible(), 'this month is not over');
  check(await pages.getByRole('row', { name: / 0$/ }).count() === 2, 'a month without a page says so');
  await shot(demo, '02-a-year');
  await demo.setViewportSize({ width: 390, height: 844 });
  await noScroll(demo, 'the Usage page');
  await shot(demo, '03-phone');

  const ops = await signIn('ops@recordant.test', '/console');
  const row = ops.getByRole('row', { name: /^Dela Cruz/ });
  await row.getByRole('cell', { name: '1,240 this month, 1,551 last' }).waitFor();
  check(true, 'our staff see the pages of this month and of the last');
  await ops.getByRole('button', { name: 'Pages read' }).click();
  check(await ops.getByRole('columnheader', { name: 'Pages read' }).getAttribute('aria-sort') !== null, 'and sort by them');
  await shot(ops, '04-console');
  await ops.setViewportSize({ width: 390, height: 844 });
  await noScroll(ops, 'the console');
  await shot(ops, '05-console-phone');
  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
