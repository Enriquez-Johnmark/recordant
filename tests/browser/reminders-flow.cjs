const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of reminders (W10.2, D-229): an admin says how many days before
// their expiry date permits are reminded of, sets a Document's review date,
// and the morning's command puts both on the Notifications page.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/reminders-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-reminders-'));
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
const folder = '01KC00000000000000000FDN01';
const permit = '01KC00000000000000000DCN01';
const lease = '01KC00000000000000000DCN02';
const app = process.env.APP || 'target/debug/recordant';
/** The day so many days from today, in Manila, as YYYY-MM-DD. */
const day = days => new Date(Date.now() + (8 + days * 24) * 3600e3).toISOString().slice(0, 10);

(async () => {
  sql(`INSERT INTO folders (company_id, id, name) VALUES ('${company}', '${folder}', 'Permits and leases')`);
  for (const [id, title, type, expiry] of [
    [permit, 'Mayor’s permit 2026, main office and warehouse in Mandaluyong, with the sanitary permit', 'permit_licence', `'${day(20)}'`],
    [lease, 'Lease of Unit 3B, ABC Realty', 'contract', 'NULL'],
  ])
    sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id, expiry_date)
         SELECT '${company}', '${id}', '${title}', u.id, 'filed', '${folder}', now(), t.id, ${expiry}
         FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = '${type}' WHERE u.email = 'demo@acme.test'`);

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

  const wide = p => p.setViewportSize({ width: 1440, height: 900 });
  const phone = p => p.setViewportSize({ width: 390, height: 844 });

  const demo = await signIn('demo@acme.test', '/inbox');
  await demo.goto(`${base}/document-types`); await demo.waitForLoadState('networkidle');
  await demo.getByRole('link', { name: /^Permit \/ Licence/ }).click(); await demo.getByRole('heading', { name: 'Permit / Licence' }).waitFor();
  check(await demo.getByText('Reminds 30 days before a Document expires.').isVisible(), 'a type reminds 30 days before unless an admin says otherwise');
  await demo.getByRole('button', { name: 'Edit', exact: true }).click();
  const days = demo.getByLabel('Remind before the expiry date');
  check(await days.inputValue() === '30', 'the form has what is set');
  await days.fill('60, soon'); await demo.getByRole('button', { name: 'Save', exact: true }).click();
  await demo.getByText('Enter days as whole numbers from 0 to 365, such as 60, 30, 7.').waitFor();
  await days.scrollIntoViewIfNeeded(); await shot(demo, '01-days-refused');
  await phone(demo); await days.scrollIntoViewIfNeeded(); await noScroll(demo, 'the form'); await shot(demo, '02-days-phone'); await wide(demo);
  await days.fill('7, 60, 21'); await demo.getByRole('button', { name: 'Save', exact: true }).click();
  await demo.getByText('Reminds 60, 21 and 7 days before a Document expires.').waitFor();
  check(true, 'the days are kept, the longest first');

  await demo.goto(`${base}/documents/${lease}`);
  await demo.getByRole('button', { name: 'Edit details' }).click();
  await demo.fill('#edit-review-date', day(0));
  await demo.locator('#edit-review-date').scrollIntoViewIfNeeded(); await shot(demo, '03-review-date');
  await demo.getByRole('button', { name: 'Save details' }).click();
  await demo.getByRole('region', { name: 'Edit details' }).waitFor({ state: 'detached' });
  await demo.waitForLoadState('networkidle'); await shot(demo, '04-document');

  execFileSync(app, ['notifications:send', '--daily'], { env: { ...process.env, DATABASE_URL: db } });
  await demo.goto(`${base}/notifications`);
  check(await demo.getByText(/^Expires on /).isVisible(), 'the permit is reminded of');
  check(await demo.getByText(/^To be reviewed on /).isVisible(), 'and so is what is to be looked at again');
  await shot(demo, '05-reminders');
  await phone(demo); await noScroll(demo, 'the Notifications page'); await shot(demo, '06-reminders-phone'); await wide(demo);

  sql(`UPDATE documents SET expiry_date = '${day(385)}' WHERE id = '${permit}'`);
  await demo.goto(`${base}/notifications`);
  check(await demo.getByText(/^To be reviewed on /).isVisible() && !await demo.getByText(/^Expires on /).isVisible(), 'a renewed permit is no longer reminded of');
  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
