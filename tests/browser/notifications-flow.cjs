const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of notifications (W10.5, D-228): Jose marks a Version of a
// Document Demo sent, Demo sees the number on every page and on a phone, reads
// it by opening the page, and chooses when to have them by email; and what
// they may no longer open is gone.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/notifications-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-notifications-'));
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
const lease = '01KC00000000000000000DCN01';
const version = '01KC00000000000000000VRN01';

(async () => {
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Jose Reyes', 'jose@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'
       ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Staff'
       WHERE u.email = 'jose@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO folders (company_id, id, name, restricted) VALUES ('${company}', '${folder}', 'Leases', true)`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
       SELECT '${company}', '01KC00000000000000000GRN01', '${folder}', id, 'manage' FROM users WHERE email = 'jose@acme.test'`);
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
       SELECT '${company}', '${lease}', 'Lease of Unit 3B, ABC Realty, with the parking slot and the storage room on the roof deck', u.id, 'filed', '${folder}', now(), t.id
       FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract' WHERE u.email = 'demo@acme.test'`);
  sql(`BEGIN;
       INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
         VALUES ('${company}', '${version}', (SELECT storage_folder || '/news-1' FROM companies WHERE id = '${company}'), repeat('a', 64), 10, 'application/pdf', 'scan.pdf');
       INSERT INTO versions (company_id, id, document_id, created_by)
         SELECT '${company}', '${version}', '${lease}', id FROM users WHERE email = 'demo@acme.test';
       COMMIT`);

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
  const menu = demo.getByRole('link', { name: /^Notifications/ });
  check(await menu.textContent() === 'Notifications', 'without news the menu has no number');
  await menu.click(); await demo.waitForURL('**/notifications');
  check(await demo.getByRole('heading', { name: 'Nothing to tell you' }).isVisible(), 'and the page says there is nothing');
  check(await demo.getByRole('radio', { name: 'Once a day' }).isChecked(), 'emails come once a day unless one says otherwise');
  await shot(demo, '01-nothing');

  const jose = await signIn('jose@acme.test', '/inbox');
  await jose.goto(`${base}/documents/${lease}`);
  await jose.getByRole('button', { name: 'Mark v1 Official' }).click();
  await jose.getByRole('button', { name: 'Mark Official', exact: true }).click();
  await jose.getByText('Version marked Official.').waitFor();
  await jose.goto(`${base}/notifications`);
  check(await jose.getByRole('heading', { name: 'Nothing to tell you' }).isVisible(), 'nobody is told of what they did themselves');

  await demo.goto(`${base}/inbox`);
  check(await menu.textContent() === 'Notifications1 new', 'the menu has the number of what is new');
  await shot(demo, '02-number');
  await phone(demo);
  const bell = demo.getByRole('link', { name: 'Notifications: 1 new' });
  check(await bell.isVisible(), 'a phone shows it above the page');
  await shot(demo, '03-number-phone');
  await bell.click(); await demo.waitForURL('**/notifications');
  check(await demo.getByText(/^Jose Reyes marked v1 Official, /).isVisible(), 'the page says who did what');
  check(await demo.getByText('New', { exact: true }).isVisible(), 'and that it is new');
  check(!await demo.getByRole('link', { name: /^Notifications: / }).isVisible(), 'opening the page is reading it');
  await noScroll(demo, 'the Notifications page');
  await shot(demo, '04-phone');
  await wide(demo);
  await shot(demo, '05-page');
  await demo.reload();
  check(!await demo.getByText('New', { exact: true }).isVisible(), 'the next time it is not new');

  await demo.getByRole('radio', { name: 'Never' }).focus(); await demo.keyboard.press('Space');
  await demo.getByRole('button', { name: 'Save' }).click();
  await demo.getByText('Saved.').waitFor();
  await demo.reload();
  check(await demo.getByRole('radio', { name: 'Never' }).isChecked(), 'the choice is kept');
  await shot(demo, '06-chosen');
  await demo.getByRole('link', { name: /^Lease of Unit 3B/ }).click(); await demo.waitForURL(`**/documents/${lease}`);
  check(true, 'the title opens the Document');

  sql(`UPDATE documents SET trashed_at = now(), trashed_by = created_by WHERE id = '${lease}'`);
  await demo.goto(`${base}/notifications`);
  check(await demo.getByRole('heading', { name: 'Nothing to tell you' }).isVisible(), 'what they can no longer open is gone');
  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
