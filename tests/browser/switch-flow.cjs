const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of several companies (W1.5, D-146): someone in two companies
// opens the switcher in the sidebar (by mouse and by keyboard), confirms the
// switch with a code, lands on the other company's Inbox, and finds a tab
// left open on the old company reloaded into the new one. The switcher is
// checked in the phone menu too.
// Needs the web server on a fresh database with the demo seed
// (README); the check adds the second company with `psql`.
// Usage: node tests/browser/switch-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-switch-'));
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
/** A code from the next 30-second step: the last one was used already. */
async function nextCode(p, secret) {
  const wait = 30000 - (Date.now() % 30000) + 500;
  await p.waitForTimeout(wait);
  return totp(secret);
}
function check(ok, what) { if (!ok) throw new Error(`failed: ${what}`); console.log(`ok: ${what}`); }
function sql(query) { return execFileSync('psql', [db, '-At', '-c', query]).toString().trim(); }

(async () => {
  // A second company for the demo person, as an invitation would make it.
  sql(`INSERT INTO companies (id, name, slug) VALUES ('01KC0000000000000000DEM002', 'Luzon Freight Services', 'luzon-freight') ON CONFLICT DO NOTHING`);
  sql(`SELECT add_presets('01KC0000000000000000DEM002') WHERE NOT EXISTS (SELECT 1 FROM roles WHERE company_id = '01KC0000000000000000DEM002')`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '01KC0000000000000000DEM002', u.id, r.id FROM users u JOIN roles r ON r.company_id = '01KC0000000000000000DEM002' AND r.name = 'Staff'
       WHERE u.email = 'demo@acme.test' ON CONFLICT DO NOTHING`);

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  const context = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
  async function page() {
    const p = await context.newPage();
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
    return p;
  }
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);

  // 1. Sign in: the first sign-in sets up an authenticator app.
  const p = await page();
  await p.goto(`${base}/login`);
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', password);
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  const secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
  const sidebar = p.locator('aside');
  check(await sidebar.getByText('Dela Cruz Trading Corp.').isVisible(), 'the sidebar names the company worked in');
  await shot(p, '01-sidebar');

  // 2. A tab left open on Dela Cruz's People page.
  const old = await page();
  await old.goto(`${base}/people`); await old.waitForLoadState('networkidle');

  // 3. The switcher by keyboard: Enter opens it, arrows move, Esc closes.
  const trigger = sidebar.getByRole('button', { name: /switch company/ });
  await trigger.focus(); await p.keyboard.press('Enter');
  const menu = p.getByRole('menu');
  await menu.waitFor();
  check(await menu.getByRole('menuitem', { name: 'Luzon Freight Services' }).isVisible(), 'the switcher lists the other company');
  check(!(await menu.getByRole('menuitem', { name: 'Dela Cruz Trading Corp.' }).count()), 'the switcher leaves out the current company');
  await p.keyboard.press('ArrowDown');
  await p.waitForTimeout(400); // the menu's fade-in
  await shot(p, '02-switcher-open');
  await p.keyboard.press('Escape');
  await menu.waitFor({ state: 'detached' });
  // The menu gives the focus back just after it is gone.
  const back = await p.waitForFunction(el => el === document.activeElement, await trigger.elementHandle(), { timeout: 5000 }).then(() => true, () => false);
  check(back, 'Esc closes the switcher and returns focus');

  // 4. Choosing the other company asks for the second step.
  await trigger.click();
  await p.getByRole('menuitem', { name: 'Luzon Freight Services' }).click();
  await p.waitForURL('**/companies/01KC0000000000000000DEM002/switch'); await p.waitForLoadState('networkidle');
  check(await p.getByRole('heading', { name: 'Switch to Luzon Freight Services' }).isVisible(), 'the switch page names the company');
  check(await p.getByRole('link', { name: 'Stay in Dela Cruz Trading Corp.' }).isVisible(), 'the switch page offers to stay');
  check(!(await p.getByText('recovery code').count()), 'no recovery codes at a switch');
  await shot(p, '03-switch-page');
  await p.fill('#code', '000000'); await p.click('button[type=submit]');
  await p.getByText("That code isn't valid").waitFor();
  await shot(p, '04-switch-wrong-code');

  // 5. The right code lands on Luzon's Inbox.
  await p.fill('#code', await nextCode(p, secret)); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
  check(await sidebar.getByText('Luzon Freight Services').isVisible(), 'the sidebar names the new company');
  await p.getByText("You're now working in Luzon Freight Services.").waitFor();
  await shot(p, '05-switched');

  // 6. The old tab reloads into Luzon when used.
  await old.locator('aside').getByRole('link', { name: 'Inbox' }).click();
  await old.getByText('You switched to Luzon Freight Services in another tab.').waitFor();
  check(await old.locator('aside').getByText('Luzon Freight Services').isVisible(), 'the old tab now shows the current company');
  await shot(old, '06-old-tab-reloaded');

  // 7. On a phone the switcher sits in the menu panel.
  await p.setViewportSize({ width: 390, height: 844 });
  await p.goto(`${base}/inbox`); await p.waitForLoadState('networkidle');
  await p.getByRole('button', { name: 'Menu' }).click();
  const panel = p.getByRole('dialog');
  await panel.getByRole('button', { name: /switch company/ }).click();
  check(await p.getByRole('menuitem', { name: 'Dela Cruz Trading Corp.' }).isVisible(), 'the phone menu switches too');
  await p.waitForTimeout(400);
  await shot(p, '07-phone-switcher');
  await p.keyboard.press('Escape');

  // 8. Staying put from the switch page changes nothing.
  await p.goto(`${base}/companies/01KC0000000000000000DEM001/switch`); await p.waitForLoadState('networkidle');
  await shot(p, '08-phone-switch-page');
  await p.getByRole('link', { name: 'Stay in Luzon Freight Services' }).click();
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
  await p.getByRole('button', { name: 'Menu' }).click();
  check(await p.getByRole('dialog').getByText('Luzon Freight Services').first().isVisible(), 'staying keeps the company');

  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
