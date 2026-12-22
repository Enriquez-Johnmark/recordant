const { chromium } = require('playwright');
const crypto = require('crypto');
// Browser check of the Document page (W2.13, D-158) for each level. Jose,
// Staff, who contributes to Finance, opens a lease from its Folder's list
// and reads every Version, the details and the changes made, with "Show
// more" by keyboard, and gets no view and no list of people. The demo admin
// also reads who opened it. Vera, a Viewer, gets the Official Version alone,
// and nothing on her page or in its data says there is a Draft or a log. All
// three pages are read on a phone. Run by hand, like folder-flow.cjs (see
// README). Needs the web server on a fresh database with the demo seed; the
// check adds the people, Finance and what is in it with `psql`.
// Usage: node tests/browser/document-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-document-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const finance = '01KC00000000000000000FDM01';
const lease = '01KC0000000000000000DCM101';
const permit = '01KC0000000000000000DCM102';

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

/** Sign in with the password and set up an authenticator (first sign-in). */
async function signIn(p, email) {
  await p.goto(`${base}/login`);
  await p.fill('#email', email); await p.fill('#password', password);
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await p.getByRole('button', { name: 'Use an authenticator app instead' }).click();
  const secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
}

(async () => {
  for (const [name, email, role] of [['Jose Reyes', 'jose@acme.test', 'Staff'], ['Vera Cruz', 'vera@acme.test', 'Viewer']]) {
    sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
         SELECT '${name}', '${email}', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'
         ON CONFLICT DO NOTHING`);
    sql(`INSERT INTO memberships (company_id, user_id, role_id)
         SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = '${role}'
         WHERE u.email = '${email}' ON CONFLICT DO NOTHING`);
  }
  sql(`INSERT INTO folders (company_id, id, parent_id, name, restricted) VALUES ('${company}', '${finance}', NULL, 'Finance', false)`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRM1' || CASE name WHEN 'Staff' THEN 1 ELSE 2 END, '${finance}', id,
              CASE name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
       FROM roles WHERE company_id = '${company}' AND name IN ('Staff', 'Viewer')`);
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id, reference, document_date, amount, currency, expiry_date, sensitivity, paper_original, paper_location, paper_keeper)
       SELECT '${company}', d.id, d.title, u.id, 'filed', '${finance}', now(), t.id, d.reference, d.dated::date, d.amount, CASE WHEN d.amount IS NOT NULL THEN 'PHP' END, d.expires::date, d.label, d.paper, d.place, d.keeper
       FROM users u, (VALUES
         ('${lease}', 'contract', 'Lease of Unit 3B, ABC Realty, with the parking slot and the storage room on the roof deck', 'LC-2025-0007', '2026-12-01', 1080000.00, '2026-06-30', 'internal', 'kept', 'Cabinet B, drawer 2', 'Accounting'),
         ('${permit}', 'contract', 'Service agreement', NULL, NULL, NULL::numeric, NULL, NULL, NULL, NULL, NULL))
         AS d (id, kind, title, reference, dated, amount, expires, label, paper, place, keeper)
       JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = d.kind
       WHERE u.email = 'demo@acme.test'`);
  // A Version as versions::add leaves it, by `email`, then each of `changes`.
  const version = (n, document, email, ...changes) => {
    const id = `01KC000000000000000VR${n}`.padEnd(26, '0').slice(0, 26);
    sql(`BEGIN;
      INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
        VALUES ('${company}', '${id}', 'k${n}', repeat('a', 64), 10, 'application/pdf', 'scan.pdf');
      INSERT INTO versions (company_id, id, document_id, created_by) SELECT '${company}', '${id}', '${document}', id FROM users WHERE email = '${email}';
      ${changes.map(change => `UPDATE version_states SET ${change} WHERE version_id = '${id}';`).join(' ')} COMMIT`);
    return id;
  };
  const official = version('A1', lease, 'demo@acme.test', "revision_label = 'Signed copy'", "state = 'official'");
  const draft = version('A2', lease, 'jose@acme.test', "revision_label = 'Rev B'");
  version('B1', permit, 'demo@acme.test');
  // What the log holds of it: filed, 21 changes of a detail, one of labels, a move of the Official, a view.
  const log = (n, action, email, kind, subject, payload, more = '') => sql(`SELECT activity_add('${company}', '01KC00000000000000AC${String(n).padStart(6, '0')}', (SELECT id FROM users WHERE email = '${email}'), '${action}', '${kind}', '${subject}', '${JSON.stringify(payload)}'::jsonb${more})`);
  log(1, 'document.uploaded', 'demo@acme.test', 'document', lease, { filename: 'lease-3b.pdf', size: 10 });
  log(2, 'document.filed', 'demo@acme.test', 'document', lease, { type: 'Contract / Agreement', folder_id: finance, file_as: 'official', title: 'Lease' });
  for (let n = 1; n <= 21; n += 1) log(10 + n, 'document.details_changed', 'jose@acme.test', 'document', lease, { old: { paper_location: `Shelf ${n}` }, new: { paper_location: `Shelf ${n + 1}` } });
  log(40, 'document.details_changed', 'demo@acme.test', 'document', lease, { old: { amount: { amount: '980000.00', currency: 'PHP' }, expiry_date: null }, new: { amount: { amount: '1080000.00', currency: 'PHP' }, expiry_date: '2026-06-30' } });
  log(41, 'version.labels_changed', 'jose@acme.test', 'version', draft, { old: { revision_label: null }, new: { revision_label: 'Rev B' } });
  log(42, 'document.viewed', 'vera@acme.test', 'document', lease, {}, ", 1, '203.0.113.7', 'Chrome on Windows'");

  const b = await chromium.launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function page(width = 1440, height = 900) {
    const context = await b.newContext({ viewport: { width, height }, deviceScaleFactor: scale });
    const p = await context.newPage();
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
    return p;
  }
  const shot = (p, name) => p.screenshot({ path: `${dir}/${name}.png`, fullPage: true });
  const open = async (p, document) => { await p.goto(`${base}/documents/${document}`); await p.waitForLoadState('networkidle'); };
  const has = async (p, text, what) => { await p.getByText(text).first().waitFor(); check(true, what); };
  const panel = (p, name) => p.getByRole('region', { name, exact: true });
  const narrow = async (p, what) => {
    await p.setViewportSize({ width: 390, height: 844 });
    check(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${what} fits a phone`);
  };

  // 1. Jose opens the lease from its Folder's list.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  await jose.goto(`${base}/folders?folder=${finance}`);
  await jose.getByRole('link', { name: /^Lease of Unit 3B/ }).click();
  await jose.waitForURL(`**/documents/${lease}`); await jose.waitForLoadState('networkidle');
  check(await jose.getByRole('link', { name: 'Folders', exact: true }).getAttribute('aria-current') === 'page', 'the side menu still says Folders');
  await has(jose, 'Official: v1', 'the page says which Version is Official');
  await has(jose, /^Expired Jun 30, 2026/, 'and that the Document has expired');
  const versions = await panel(jose, 'Versions').getByRole('listitem').allInnerTexts();
  check(versions.length === 2 && /v2 · Rev B/.test(versions[0]) && /Draft/.test(versions[0]) && /Based on v1/.test(versions[0]) && /Added by Jose Reyes/.test(versions[0]), 'Jose sees the Draft first, what it is based on and who added it');
  await has(jose, 'Cabinet B, drawer 2', 'where the paper is');
  const activity = panel(jose, 'Activity');
  const entries = () => activity.locator('ol > li');
  check(await entries().count() === 20, 'the newest 20 entries');
  await has(activity, 'Amount: PHP 980,000.00 → changed to PHP 1,080,000.00', 'an old and a new value').catch(async () => {
    check(/Amount: PHP 980,000\.00.*PHP 1,080,000\.00/s.test(await activity.innerText()), 'an old and a new value');
  });
  check(!/viewed|203\.0\.113\.7/.test(await jose.content()), 'who opened it is not told to someone who contributes');
  check(await jose.getByText('Everyone who can open it').count() === 0, 'nor who can open it');
  await shot(jose, '01-contribute');
  await activity.getByRole('button', { name: 'Show more' }).focus(); await jose.keyboard.press('Enter');
  await activity.getByText('filed it in Finance as Contract / Agreement, Official').waitFor();
  check(await entries().count() === 25, '“Show more” brings the rest');
  check(await jose.evaluate(() => document.activeElement?.matches('#activity-entries > li:nth-child(21)')), 'and focus goes to the first of them');
  check(await activity.getByRole('button', { name: 'Show more' }).count() === 0, 'with nothing more to show');
  await jose.getByText('Why can I open this?').click();
  await has(jose, /Staff/, 'why he can open it');
  await narrow(jose, 'his page'); await shot(jose, '02-contribute-phone');
  await jose.getByRole('link', { name: 'Back to Finance' }).click(); await jose.waitForURL(/folders\?folder=/);
  check(true, 'and the way back is the Folder');

  // 2. The admin manages every Folder: also who opened it, and who can.
  const admin = await page();
  await signIn(admin, 'demo@acme.test'); await open(admin, lease);
  await has(panel(admin, 'Activity'), 'viewed v1', 'the admin sees who opened it');
  await has(admin, 'Chrome on Windows · 203.0.113.7', 'and from where');
  await admin.getByText('Everyone who can open it').click();
  await has(admin, 'jose@acme.test', 'and everyone who can');
  await shot(admin, '03-manage');

  // 3. Vera views: the Official Version alone, and no sign of more.
  const vera = await page();
  await signIn(vera, 'vera@acme.test'); await open(vera, lease);
  await has(panel(vera, 'Official Version'), 'v1 · Signed copy', 'Vera gets the Official Version');
  const hers = await vera.content();
  const sign = hers.match(/.{0,40}(?:Draft|Rev B|Activity|based_on|superseded).{0,40}/i);
  if (sign) console.log('a sign:', sign[0]);
  check(!/Draft|draft|Rev B|Activity|based_on|superseded/i.test(hers), 'nothing in her page or its data says there is a Draft or a log');
  check(!hers.includes(draft) && !hers.includes(official), 'nor gives a Version’s key');
  await shot(vera, '04-view'); await narrow(vera, 'her page'); await shot(vera, '05-view-phone');
  await open(vera, permit);
  await has(vera, 'This Document has no Official Version now.', 'one with only a Draft says there is no Official Version');
  check(!/draft/i.test(await vera.content()), 'and not why');
  await shot(vera, '06-no-official-phone');

  console.log('page errors:', JSON.stringify(errs));
  await b.close();
  if (errs.length) process.exit(1);
})().catch(e => { console.error(e); process.exit(1); });
