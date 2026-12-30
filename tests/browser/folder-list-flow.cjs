const { launch, withTheApp, typeDay } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the Folder list (W2.13, D-158): Jose, Staff, who
// contributes to Finance, reads its Documents newest first with where each
// stands, sorts from a header and from "Sort by", filters by type, by date
// and by a field of the type, removes a filter, turns the page, and goes
// Back to the list he had. Vera, a Viewer, is told of no Draft. The same is
// read on a phone, where the tree is a button and each Document is stacked.
// axe finds no serious issue on either, and Jose does it all again with the
// keyboard alone. Needs the web server on a
// fresh database with the demo seed; the check adds Jose, Vera, Finance and
// what is in it with `psql`.
// Usage: node tests/browser/folder-list-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { accessible, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-list-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const finance = '01KC00000000000000000FDM01';
const payables = '01KC00000000000000000FDM02';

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
  await withTheApp(p);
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
  sql(`INSERT INTO folders (company_id, id, parent_id, name, restricted) VALUES
       ('${company}', '${finance}', NULL, 'Finance', false), ('${company}', '${payables}', '${finance}', 'Payables', false)`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRM1' || CASE name WHEN 'Staff' THEN 1 ELSE 2 END, '${finance}', id,
              CASE name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
       FROM roles WHERE company_id = '${company}' AND name IN ('Staff', 'Viewer')`);
  // 57 Documents: 54 receipts, and three that differ in every way shown.
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id, reference, document_date, amount, currency)
       SELECT '${company}', '01KC0000000000000000DCM' || lpad(n::text, 3, '0'), 'Official receipt ' || n, u.id, 'filed', '${finance}', now(), t.id,
              'OR-' || lpad(n::text, 5, '0'), date '2026-01-01' + n, 100 * n + 0.5, 'PHP'
       FROM users u, document_types t, generate_series(1, 54) n
       WHERE u.email = 'demo@acme.test' AND t.company_id = '${company}' AND t.preset_key = 'payment_receipt'`);
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id, reference, document_date, amount, currency, expiry_date, sensitivity)
       SELECT '${company}', '01KC0000000000000000DCM' || d.n, d.title, u.id, 'filed', '${finance}', now(), t.id, d.reference, d.dated::date, d.amount, d.currency, d.expires::date, d.label
       FROM users u, (VALUES
         ('101', 'contract', 'Lease of Unit 3B, ABC Realty, with the parking slot and the storage room on the roof deck', 'LC-2025-0007', '2026-12-01', 1080000.00, 'PHP', '2026-06-30', 'internal'),
         ('102', 'purchase_invoice', 'Invoice, Cebu Paper Supply', 'CPS-88121', '2026-12-10', 24500.75, 'USD', NULL, NULL),
         ('103', 'contract', 'Service agreement, draft terms', NULL, '2026-11-20', NULL, NULL, NULL, 'confidential'))
         AS d (n, kind, title, reference, dated, amount, currency, expires, label)
       JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = d.kind
       WHERE u.email = 'demo@acme.test'`);
  // The two contracts start on different days (W9.7).
  sql(`UPDATE documents d SET type_details = jsonb_build_object(f.id, CASE WHEN d.id LIKE '%101' THEN '2025-07-01' ELSE '2026-12-15' END)
       FROM document_type_fields f JOIN document_types t ON t.company_id = f.company_id AND t.id = f.type_id AND t.preset_key = 'contract'
       WHERE f.company_id = '${company}' AND f.preset_key = 'start_date' AND d.company_id = f.company_id AND d.document_type_id = t.id`);
  // Every Document has Version 1; the lease a Draft after its Official one.
  const version = (n, document, state) => {
    const id = `01KC000000000000000VR${n}`.padEnd(26, '0').slice(0, 26);
    sql(`BEGIN;
      INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
        VALUES ('${company}', '${id}', (SELECT storage_folder || '/k${n}' FROM companies WHERE id = '${company}'), repeat('a', 64), 10, 'application/pdf', 'scan.pdf');
      INSERT INTO versions (company_id, id, document_id, created_by) SELECT '${company}', '${id}', '${document}', id FROM users WHERE email = 'demo@acme.test';
      ${state ? `UPDATE version_states SET state = '${state}' WHERE version_id = '${id}';` : ''} COMMIT`);
  };
  version('A1', '01KC0000000000000000DCM101', 'official'); version('A2', '01KC0000000000000000DCM101');
  version('B1', '01KC0000000000000000DCM102', 'official'); version('C1', '01KC0000000000000000DCM103');

  const b = await launch();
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
  const open = async (p, query = '') => { await p.goto(`${base}/folders?folder=${finance}${query}`); await p.waitForLoadState('networkidle'); };
  const row = (p, n) => p.getByRole('table').locator('tbody tr').nth(n);
  const total = async (p, text) => { await p.getByRole('paragraph').filter({ hasText: new RegExp(`^${text}$`) }).waitFor(); check(true, `the list says “${text}”`); };
  const pick = async (p, label, option) => { await p.getByLabel(label, { exact: true }).click(); await p.getByRole('option', { name: option, exact: true }).click();
    // Closing, it gives the focus back, which would take a key pressed elsewhere.
    await p.getByRole('listbox').waitFor({ state: 'detached' }); await p.waitForFunction(() => document.activeElement.getAttribute('role') !== 'option'); };

  // 1. Newest document date first, 50 a page, with where each stands.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  await open(jose);
  await total(jose, '57 Documents');
  check((await row(jose, 0).textContent()).includes('Invoice, Cebu Paper Supply'), 'the newest document date is first');
  check((await row(jose, 0).textContent()).includes('USD 24,500.75'), 'an amount shows with its currency');
  const lease = await row(jose, 1).textContent();
  check(lease.includes('Official') && lease.includes('v2 is a Draft') && lease.includes('Expired'), 'the lease is Official and Expired, with a newer Draft');
  check((await row(jose, 2).textContent()).includes('No Official version'), 'one with only a Draft has no Official version');
  await shot(jose, '01-list'); await accessible(jose, 'the list');

  // 2. A header sorts, and turns round; "Sort by" has the rest.
  await jose.getByRole('button', { name: 'Amount', exact: true }).click(); await jose.waitForURL('**sort=amount**');
  check(await jose.getByRole('columnheader', { name: 'Amount' }).getAttribute('aria-sort') === 'descending', 'Amount leads, largest first');
  await jose.getByRole('button', { name: 'Amount', exact: true }).click(); await jose.waitForURL('**direction=asc**');
  check(await jose.getByRole('columnheader', { name: 'Amount' }).getAttribute('aria-sort') === 'ascending', 'and turns round');
  await pick(jose, 'Sort by', 'Earliest expiry date'); await jose.waitForURL('**sort=expiry_date**');
  await jose.getByText('Expires Jun 30, 2026').first().waitFor();
  check(true, 'the date it is sorted by is shown');

  // 3. The second page, and Back.
  await open(jose);
  await jose.getByRole('link', { name: 'Next' }).click(); await jose.waitForURL('**page=2');
  check(await jose.getByText('51 to 57 of 57').isVisible(), 'the second page says where it is');
  await shot(jose, '02-second-page');

  // 4. Filters: the type applies at once, the rest with the button.
  await pick(jose, 'Type', 'Contract / Agreement'); await jose.waitForURL('**type=**');
  await total(jose, '2 Documents match');
  check(!jose.url().includes('page='), 'a new filter starts from the first page');
  await jose.getByLabel('Dated from').fill('2026-12-01'); await jose.getByLabel('Dated from').press('Enter');
  await total(jose, '1 Document matches');
  await jose.getByRole('button', { name: 'More filters' }).click();
  await jose.getByLabel('Amount from').fill('much'); await jose.getByRole('button', { name: 'Apply filters' }).click();
  check(await jose.getByText('Enter an amount, such as 1,234.50.').isVisible(), 'an amount that is not one is explained');
  await jose.getByLabel('Amount from').fill('1,000,000'); await jose.getByRole('button', { name: 'Apply filters' }).click();
  await jose.getByRole('button', { name: 'Remove filter: Amount: from PHP 1,000,000.00' }).waitFor();
  await shot(jose, '03-filters'); await accessible(jose, 'the list with every filter shown');
  await jose.getByRole('button', { name: /^Remove filter: Document date/ }).click();
  await jose.waitForFunction(() => !location.search.includes('dated_from'));
  check(await jose.getByText('1 Document matches').evaluate(e => e === document.activeElement), 'after removing a filter, focus is on what the list holds');
  await jose.goBack(); await jose.waitForFunction(() => location.search.includes('dated_from'));
  check(await jose.waitForFunction(() => [...document.querySelectorAll('input[type=date]')].some((input) => input.value === '2026-12-01'), null, { timeout: 5000 }).then(() => true, () => false), 'Back brings the list back, filters and all');
  await jose.getByLabel('Reference has').fill('nowhere'); await jose.getByLabel('Reference has').press('Enter');
  await jose.getByRole('heading', { name: 'No Document matches these filters' }).waitFor();
  await shot(jose, '04-no-match'); await accessible(jose, 'a list with no match');
  await jose.getByRole('button', { name: 'Clear all filters' }).click();
  await total(jose, '57 Documents');

  // A type's own dates, numbers and amounts are looked for from one to another (W9.7).
  await pick(jose, 'Type', 'Contract / Agreement'); await jose.waitForURL('**type=**');
  await pick(jose, 'A field of this type', 'Start date');
  await jose.getByLabel('Start date from').fill('2025-01-01'); await jose.getByLabel('Start date to').fill('2025-12-31');
  await jose.getByRole('button', { name: 'Apply filters' }).click();
  await total(jose, '1 Document matches');
  await shot(jose, '04b-range'); await accessible(jose, 'a range of a field');
  await jose.getByLabel('Start date from').fill(''); await jose.getByLabel('Start date to').fill('2026-12-15'); await jose.getByLabel('Start date to').press('Enter');
  await total(jose, '2 Documents match');
  await jose.getByRole('button', { name: 'Remove filter: Start date: up to Dec 15, 2026' }).click();
  await jose.waitForFunction(() => !location.search.includes('value_to'));
  check(await jose.getByLabel('Start date to').count() === 0, 'removing it takes the field away too');
  await pick(jose, 'Type', 'Invoice (purchase)'); await pick(jose, 'A field of this type', 'VAT');
  await jose.getByLabel('VAT from').fill('much'); await jose.getByRole('button', { name: 'Apply filters' }).click();
  await jose.getByText('Enter an amount, such as 1,234.50.').waitFor();
  check(await jose.getByLabel('Currency of VAT').isVisible(), 'an amount asks for its currency');
  await shot(jose, '04c-amounts'); await accessible(jose, 'a range of amounts');
  await jose.setViewportSize({ width: 390, height: 844 }); await shot(jose, '04d-amounts-phone');
  check(!(await jose.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)), 'which fits a phone');
  await jose.setViewportSize({ width: 1440, height: 900 });

  // 5. A Folder with nothing in it says what to do, and the tabs have addresses.
  await jose.goto(`${base}/folders?folder=${payables}`); await jose.waitForLoadState('networkidle');
  check(await jose.getByRole('heading', { name: 'No Documents filed here yet' }).isVisible(), 'an empty Folder says so');
  await shot(jose, '05-empty'); await accessible(jose, 'an empty Folder');
  await jose.getByRole('link', { name: 'Access and settings' }).click(); await jose.waitForURL('**tab=access');
  await shot(jose, '06-access'); await accessible(jose, 'the Access and settings tab');

  // 6. Vera, with View, is told of no Draft, on the page or in its data.
  const vera = await page();
  await signIn(vera, 'vera@acme.test');
  await open(vera);
  check(!/is a Draft|"waiting_draft":\d/.test(await vera.content()), 'someone with View is told of no Draft');
  check((await row(vera, 2).textContent()).includes('No Official version'), 'only that there is no Official version');

  // 7. On a phone: the list first, each Document stacked, nothing sideways.
  const phone = await page(390, 844);
  await phone.context().addCookies(await jose.context().cookies());
  await open(phone);
  check(await phone.getByRole('list', { name: 'Documents in this Folder' }).isVisible() && !(await phone.getByRole('table').isVisible()), 'each Document is stacked');
  check(!(await phone.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)), 'the page does not scroll sideways on a phone');
  await phone.screenshot({ path: `${dir}/07-phone.png` }); await accessible(phone, 'the list on a phone');
  await phone.getByRole('button', { name: 'More filters' }).click();
  check(!(await phone.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)), 'nor with every filter shown');
  const inside = await phone.getByRole('form', { name: 'Filter Documents' }).evaluate(form => {
    const edge = form.getBoundingClientRect().right;
    return [...form.querySelectorAll('input, button')].every(e => e.getBoundingClientRect().right <= edge && e.getBoundingClientRect().right <= e.closest('.grid').getBoundingClientRect().right + 1);
  });
  check(inside, 'and each filter keeps to its own place');
  await phone.screenshot({ path: `${dir}/08-phone-filters.png` }); await accessible(phone, 'every filter on a phone');

  // 8. The keyboard alone: from here on nothing is clicked.
  const press = (p, ...keys) => keys.reduce((before, key) => before.then(() => p.keyboard.press(key)), Promise.resolve());
  await open(phone);
  const tree = phone.getByRole('button', { name: /^Folders/ });
  await reach(phone, tree, 'the Folders button on a phone'); await press(phone, 'Enter');
  await reach(phone, phone.getByRole('link', { name: /^Payables/ }), 'a Folder in the tree'); await accessible(phone, 'the open tree on a phone');
  await press(phone, 'Enter'); await phone.waitForURL(`**folder=${payables}**`);
  check(true, 'Enter opens it');
  await open(jose);
  await reach(jose, jose.getByLabel('Type', { exact: true }), 'the Type filter'); await press(jose, 'Enter');
  await jose.getByRole('option', { name: 'Contract / Agreement', exact: true }).waitFor(); await accessible(jose, 'the open Type menu', '[role=listbox]');
  await jose.keyboard.type('Contract');
  // The menu goes to what was typed a moment later, and Enter takes where it is.
  await jose.locator('[role=option]:focus', { hasText: 'Contract / Agreement' }).waitFor();
  await press(jose, 'Enter'); await jose.waitForURL('**type=**'); await total(jose, '2 Documents match');
  await reach(jose, jose.getByLabel('Dated from'), 'the date'); await typeDay(jose, '2026-12-01'); await press(jose, 'Enter');
  await total(jose, '1 Document matches');
  await reach(jose, jose.getByRole('button', { name: /^Remove filter: Document date/ }), 'the filter’s own button'); await press(jose, 'Enter');
  await total(jose, '2 Documents match');
  await reach(jose, jose.getByRole('button', { name: 'Amount', exact: true }), 'the Amount header'); await press(jose, 'Enter'); await jose.waitForURL('**sort=amount**');
  await reach(jose, jose.getByRole('link', { name: /^Lease of Unit 3B/ }), 'a Document'); await press(jose, 'Enter');
  await jose.waitForURL('**/documents/*'); await jose.getByRole('heading', { level: 1, name: /^Lease of Unit 3B/ }).waitFor();
  check(true, 'and Enter opens the Document');

  console.log('page errors:', JSON.stringify(errs));
  check(errs.length === 0, 'no page errors');
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
