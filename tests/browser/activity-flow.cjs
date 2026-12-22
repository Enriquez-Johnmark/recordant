const { chromium } = require('playwright');
const crypto = require('crypto');
// Browser check of the Activity page (W5.4, D-162): the demo user, an admin,
// reads who did what, narrows it by kind, person, days and one Document,
// pages back and forth, and exports what the filters find: the password is
// asked for, the file holds what the page shows, and the export joins the
// list. Nothing of a Confidential folder she cannot open is there, and the
// page says so whatever there is. She gets here from a Document's page too.
// Jose, Staff, has no such page. A phone shows it all without scrolling
// sideways. Run by hand, like folder-list-flow.cjs (see README). Needs the
// web server on a fresh database with the demo seed; the check adds Jose,
// Finance, Personnel and what happened in them with `psql`.
// Usage: node tests/browser/activity-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { accessible, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-activity-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const finance = '01KC00000000000000000FDA01';
const personnel = '01KC00000000000000000FDA02';
const lease = '01KC0000000000000000DCA101';
const letter = '01KC0000000000000000DCA102';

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

/** An entry by the demo user or Jose, as the app writes it. */
let entries = 0;
const id = () => `01KC000000000000000ACT${String(++entries).padStart(4, '0')}`;
function entry(by, action, kind, about, payload = {}, access = false) {
  return `SELECT activity_add('${company}', '${id()}', (SELECT id FROM users WHERE email = '${by}@acme.test'), '${action}', '${kind}', ${about ? `'${about}'` : 'NULL'}, '${JSON.stringify(payload).replace(/'/g, "''")}'::jsonb${access ? ", 1, '203.0.113.7', 'Chrome on Windows'" : ''});`;
}

(async () => {
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Jose Reyes', 'jose@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Staff' WHERE u.email = 'jose@acme.test'`);
  sql(`INSERT INTO folders (company_id, id, name) VALUES ('${company}', '${finance}', 'Finance'), ('${company}', '${personnel}', 'Personnel')`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, user_id, level) SELECT '${company}', '01KC00000000000000000GRA1' || n, f, u.id, 'manage'
       FROM users u, (VALUES (1, '${finance}'), (2, '${personnel}')) AS g (n, f) WHERE u.email = 'jose@acme.test'`);
  sql(`UPDATE folders SET marked_confidential = true WHERE id = '${personnel}'`);
  check(sql(`SELECT confidential FROM folders WHERE id = '${personnel}'`) === 't', 'Personnel is Confidential');
  for (const [doc, title, folder, n] of [[lease, 'Lease of Unit 3B, ABC Realty', finance, 1], [letter, 'Notice to explain, R. Dizon', personnel, 2]]) {
    sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
         SELECT '${company}', '${doc}', '${title}', u.id, 'filed', '${folder}', now(), t.id FROM users u, document_types t
         WHERE u.email = 'jose@acme.test' AND t.company_id = '${company}' AND t.preset_key = 'contract'`);
    const version = `01KC000000000000000VRA000${n}`;
    sql(`BEGIN; INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
           VALUES ('${company}', '${version}', 'ka${n}', repeat('a', 64), 10, 'application/pdf', 'scan.pdf');
         INSERT INTO versions (company_id, id, document_id, created_by) SELECT '${company}', '${version}', '${doc}', id FROM users WHERE email = 'jose@acme.test'; COMMIT`);
  }
  // Sixty renames first, then a day's work, some of it in Personnel.
  sql(Array.from({ length: 60 }, (_, n) => entry('demo', 'folder.renamed', 'folder', finance, { old: `Finance ${n}`, new: `Finance ${n + 1}` })).join(' '));
  for (const each of [
    entry('jose', 'document.uploaded', 'document', lease, { filename: 'lease-3b-scan.pdf' }),
    entry('jose', 'document.filed', 'document', lease, { folder_id: finance, type: 'Contract / Agreement', file_as: 'official', title: 'Lease of Unit 3B, ABC Realty' }),
    entry('demo', 'document.details_changed', 'document', lease, { old: { reference: null, amount: { amount: '25000', currency: 'PHP' } }, new: { reference: 'LC-2025-0007', amount: { amount: '27500.5', currency: 'PHP' } }, labels: {} }),
    entry('jose', 'document.filed', 'document', letter, { folder_id: personnel, type: 'Contract / Agreement', file_as: 'draft', title: 'Notice to explain, R. Dizon' }),
    entry('jose', 'document.viewed', 'document', letter, {}, true),
    entry('demo', 'invitation.sent', 'invitation', '01KC000000000000000NVT0001', { email: 'ana.reyes@acme.test', role: 'Staff' }),
    entry('jose', 'document.downloaded', 'document', lease, {}, true),
  ]) sql(each);

  const b = await chromium.launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function page(width = 1440, height = 900) {
    const context = await b.newContext({ viewport: { width, height }, deviceScaleFactor: scale, acceptDownloads: true });
    const p = await context.newPage();
    p.setDefaultTimeout(10000);
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
    return p;
  }
  const shot = (p, name) => p.screenshot({ path: `${dir}/${name}.png`, fullPage: true });
  const settle = p => p.waitForLoadState('networkidle');
  const rows = p => p.locator('tbody tr');
  const list = p => rows(p).allInnerTexts();
  const sideways = p => p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
  const choose = async (p, label, option) => { await p.getByLabel(label, { exact: true }).click(); await p.getByRole('option', { name: option }).click(); await settle(p); };
  const chip = (p, name) => p.getByRole('button', { name: `Remove filter: ${name}` });

  // 1. Newest first, in plain sentences, with nothing of Personnel.
  const p = await page();
  await signIn(p, 'demo@acme.test');
  await p.getByRole('navigation').getByRole('link', { name: 'Activity' }).click(); await p.waitForURL('**/activity'); await settle(p);
  check(await p.getByText('Activity in Confidential folders you can’t open is not shown.').isVisible(), 'the page says what it leaves out');
  const first = await list(p);
  check(first.length === 50, 'fifty entries to a page');
  check(/Jose Reyes downloaded v1/.test(first[0]) && /Chrome on Windows · 203\.0\.113\.7/.test(first[0]), 'the newest is Jose’s download, with where from');
  check(/invited ana\.reyes@acme\.test as Staff/.test(first[1]), 'then the invitation, with no gap where Personnel was');
  check(/Reference: added LC-2025-0007/.test(first[2]) && /Amount: PHP 25,000\.00 .*PHP 27,500\.50/s.test(first[2]), 'old and new values are shown');
  check(!/Personnel|Notice to explain/.test(await p.content()), 'nothing in the page names Personnel');
  await accessible(p, 'the Activity page');
  await shot(p, '01-newest');

  // 2. Older, newer.
  await p.getByRole('link', { name: 'Older', exact: true }).click(); await p.waitForURL('**before=**'); await settle(p);
  check((await list(p)).length === 15, 'the rest on the next page');
  check(await p.getByRole('button', { name: 'Older', exact: true }).isDisabled(), 'and no more after it');
  await p.getByRole('link', { name: 'Newer', exact: true }).click(); await p.waitForURL('**after=**'); await settle(p);
  check((await list(p))[0] === first[0], 'Newer goes back to the start');

  // 3. The filters, each in the address and removed by its own button.
  await choose(p, 'What', 'Views, downloads and exports'); await p.waitForURL('**kind=access**');
  check((await list(p)).length === 1, 'one download');
  await chip(p, 'Views, downloads and exports').click(); await settle(p);
  await p.waitForFunction(() => document.activeElement?.id === 'entries-title');
  check(true, 'focus goes to the list when a filter is removed');
  await choose(p, 'Person', 'Jose Reyes'); await p.waitForURL('**person=**');
  check((await list(p)).length === 3, 'three by Jose that she may see');
  await p.getByLabel('From', { exact: true }).fill('2026-12-02'); await p.getByLabel('To', { exact: true }).fill('2026-12-01');
  await p.getByRole('button', { name: 'Apply' }).click();
  check(await p.getByText('This is before the first day.').isVisible(), 'days the wrong way round are explained');
  await shot(p, '02-wrong-days');
  await p.getByLabel('From', { exact: true }).fill('2020-01-01'); await p.getByLabel('To', { exact: true }).fill('2020-01-31');
  await p.getByLabel('To', { exact: true }).press('Enter'); await p.waitForURL('**to=2020-01-31**'); await settle(p);
  check(await p.getByRole('heading', { name: 'Nothing matches these filters' }).isVisible(), 'nothing then, and the page says how to go on');
  await accessible(p, 'the page with nothing found');
  await shot(p, '03-nothing');
  await p.getByRole('button', { name: 'Clear all filters' }).click(); await p.waitForURL(`${base}/activity`); await settle(p);
  await rows(p).first().getByRole('button', { name: 'Everything about Lease' }).click(); await p.waitForURL(`**about=${lease}**`); await settle(p);
  check((await list(p)).length === 4, 'everything about the lease');
  check(await chip(p, 'Everything about Lease of Unit 3B, ABC Realty').isVisible(), 'and the page names it');
  await shot(p, '04-about');

  // 4. The export: password first, then the file, then its own entry.
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await p.getByRole('button', { name: 'Export these as CSV' }).click();
  await p.getByRole('dialog').waitFor();
  check(await p.evaluate(() => document.activeElement?.id) === 'reentry-password', 'the password is asked for, with focus in its field');
  const saved = p.waitForEvent('download');
  await p.fill('#reentry-password', password); await p.keyboard.press('Enter');
  const file = await saved;
  check(/^recordant-activity-\d{4}-\d\d-\d\d\.csv$/.test(file.suggestedFilename()), 'the file has the day in its name');
  const csv = fs.readFileSync(await file.path(), 'utf8');
  check(csv.trim().split('\r\n').length === 5 && /\+08:00","Jose Reyes","downloaded v1"/.test(csv), 'it holds the four entries, with the zone');
  await p.getByText('Exported. The Activity log keeps a record of this export.').waitFor();
  await shot(p, '05-exported');
  await p.goto(`${base}/activity`); await settle(p);
  const newest = (await list(p))[0];
  check(/exported the Activity log \(4 entries\)/.test(newest) && /Only about one Document, Folder or Contact/.test(newest), 'the export is in the list with its filters');

  // 5. From the Document's page.
  await p.goto(`${base}/documents/${lease}`); await settle(p);
  await p.getByRole('link', { name: 'See it on the Activity page' }).click(); await p.waitForURL(`**/activity?about=${lease}`); await settle(p);
  check((await list(p)).length === 4, 'a Document’s page leads to everything about it');

  // 6. With the keyboard alone.
  await p.goto(`${base}/activity`); await settle(p);
  await reach(p, p.getByRole('button', { name: 'Export as CSV' }), 'the export');
  await reach(p, p.getByLabel('Person', { exact: true }), 'the filters');
  await reach(p, rows(p).nth(1).getByRole('button', { name: /^Everything about/ }).or(rows(p).nth(2).getByRole('button', { name: /^Everything about/ })).first(), 'an entry');

  // 7. A phone.
  const phone = await page(390, 844);
  await phone.context().addCookies(await p.context().cookies());
  await phone.goto(`${base}/activity`); await settle(phone);
  check(!(await sideways(phone)), 'a phone does not scroll sideways');
  await accessible(phone, 'the Activity page on a phone');
  await phone.screenshot({ path: `${dir}/06-phone.png` });
  await phone.goto(`${base}/activity?about=${lease}`); await settle(phone);
  await shot(phone, '07-phone-about');

  // 8. Jose, Staff, has no such page.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  check(await jose.getByRole('navigation').getByRole('link', { name: 'Activity' }).count() === 0, 'Staff has no Activity in the sidebar');
  const answer = await jose.goto(`${base}/activity`);
  check(answer.status() === 403, 'and its address is refused');

  check(errs.length === 0, `no errors in the browser console ${errs.join(' | ')}`);
  await b.close();
})().catch((e) => { console.error(e.message); process.exit(1); });
