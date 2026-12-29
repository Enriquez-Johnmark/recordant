const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the Search page (W4.6, D-204): Pia, Staff, searches with
// the keyboard alone, is shown the page of the file the words are on, with
// the words marked; narrows the results by type and Folder, whose counts are
// hers alone; finds a TIN written another way; is told that "OR" was read as
// a Document type and searches for the word instead; and finds nothing of a
// Folder closed to her. With older Versions included she finds what a
// withdrawn one says (W9.3). "Renta" finds "rent", and "meralko" is asked about
// (W9.4). A question about a Contact is answered with the Fact of today, or of
// another day she asks for (W14.18). What she types is never in the address, and Back
// from a Document shows her results again. axe runs on every state, and a
// phone shows them without scrolling sideways. Needs the web server on a
// fresh database with the demo seed; the check adds the rest with `psql`.
// Usage: node tests/browser/search-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { accessible, reach, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-search-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const id = (kind, n) => `01KC0000000000000000${kind}${String(n).padStart(4, '0')}`;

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
function sql(query) { return execFileSync('psql', [db, '-v', 'ON_ERROR_STOP=1', '-At', '-c', query]).toString().trim(); }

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

/** A filed Document with one Official Version and the text of its pages. */
function document(n, { title, folder, type, dated = null, reference = null, pages }) {
  const text = (value) => (value === null ? 'NULL' : `'${value.replaceAll("'", "''")}'`);
  sql(`INSERT INTO documents (company_id, id, title, status, folder_id, document_type_id, document_date, reference, created_by, filed_by, filed_at)
       SELECT '${company}', '${id('DC', n)}', ${text(title)}, 'filed', '${folder}', t.id, ${text(dated)}, ${text(reference)}, u.id, u.id, now()
       FROM users u, document_types t WHERE u.email = 'demo@acme.test' AND t.company_id = '${company}' AND t.name LIKE '${type}%'`);
  sql(`BEGIN; INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
       SELECT '${company}', '${id('VR', n)}', storage_folder || '/search-${n}', md5('${n}') || md5('${n}'), 10, 'application/pdf', 'file-${n}.pdf' FROM companies WHERE id = '${company}';
       INSERT INTO versions (company_id, id, document_id, created_by) SELECT '${company}', '${id('VR', n)}', '${id('DC', n)}', id FROM users WHERE email = 'demo@acme.test'; COMMIT`);
  sql(`UPDATE version_states SET state = 'official' WHERE version_id = '${id('VR', n)}'`);
  sql(`INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ('${company}', '${id('VR', n)}', 'read', ${pages.length}, ${pages.length})`);
  pages.forEach((body, at) => sql(`INSERT INTO page_texts (company_id, version_id, page, body, read_from) VALUES ('${company}', '${id('VR', n)}', ${at + 1}, ${text(body)}, 'file')`));
}

(async () => {
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Pia Santos', 'pia@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Staff'
       WHERE u.email = 'pia@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO folders (company_id, id, name) VALUES ('${company}', '${id('FD', 1)}', 'Payables'), ('${company}', '${id('FD', 2)}', 'Receipts'), ('${company}', '${id('FD', 3)}', 'Board only')`);
  for (const n of [1, 2]) {
    sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
         SELECT '${company}', '${id('GR', n)}', '${id('FD', n)}', id, 'contribute' FROM roles WHERE company_id = '${company}' AND name = 'Staff'`);
  }
  document(1, {
    title: 'Meralco bill, March 2026', folder: id('FD', 1), type: 'Invoice (purchase)', dated: '2026-03-31', reference: 'SOA-2026-0331',
    pages: ['Manila Electric Company\nStatement of account', `${'Your meter was read by our staff in the usual way. '.repeat(6)}Meralco billing period March 2026, total amount due 8,452.30. TIN 000-101-528-000. Pay at any branch or online.`],
  });
  document(2, { title: 'Meralco payment, 8 April 2026', folder: id('FD', 2), type: 'Payment Receipt', dated: '2026-04-08', pages: ['OR No. 4521 received from Acme for the Meralco account, March billing'] });
  document(3, { title: 'Rent or purchase of the generator', folder: id('FD', 1), type: 'Supporting Document', pages: ['Shall we rent or buy? See OR 4521.'] });
  document(4, { title: 'Meralco takeover, for the board', folder: id('FD', 3), type: 'Supporting Document', pages: ['Meralco March secretproject'] });
  document(5, { title: 'Lease of the old branch', folder: id('FD', 1), type: 'Contract', pages: ['Cover page', 'Basement parking is included for two vehicles.'] });
  sql(`UPDATE version_states SET state = 'withdrawn', reason = 'The branch has closed' WHERE version_id = '${id('VR', 5)}'`);
  sql(`UPDATE page_texts SET read_from = 'picture', sure = 71 WHERE version_id = '${id('VR', 3)}'`);
  for (let n = 10; n < 35; n += 1) document(n, { title: `Water bill ${n}`, folder: id('FD', 1), type: 'Invoice (purchase)', dated: '2025-01-15', pages: ['Maynilad'] });

  // What the bill says of a Contact, on some days, and what only the board may know.
  sql(`INSERT INTO contacts (company_id, id, name, kind, supplier, created_by) SELECT '${company}', '${id('CN', 1)}', 'Santos Bakery', 'organisation', true, id FROM users WHERE email = 'demo@acme.test'`);
  for (const [n, from, amount, days] of [[1, 1, 30000, ["'2020-01-01'", "'2021-01-01'"]], [2, 1, 45000, ["'2021-01-01'", 'NULL']], [3, 4, 99000, ["'2021-01-01'", 'NULL']]]) {
    sql(`BEGIN; INSERT INTO facts (company_id, id, contact_id, name, kind, amount_value, currency, valid_from, valid_to, beside_others, recorded_by, source_version_id, source_page)
         SELECT '${company}', '${id('FC', n)}', '${id('CN', 1)}', 'Monthly rent', 'amount', ${amount}, 'PHP', ${days.join()}, ${n === 3}, id, '${id('VR', from)}', 1 FROM users WHERE email = 'demo@acme.test';
         INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by) SELECT '${company}', '${id('FC', n)}', '${id('VR', from)}', 1, id FROM users WHERE email = 'demo@acme.test'; COMMIT`);
  }

  const browser = await launch();
  const problems = [];
  const open = async (viewport) => {
    const context = await browser.newContext({ viewport, deviceScaleFactor: scale });
    const page = await context.newPage();
    page.on('pageerror', (error) => problems.push(String(error)));
    page.on('console', (message) => { if (message.type() === 'error') problems.push(message.text()); });
    page.on('request', (request) => { if (/meralco|meralko|secretproject/i.test(decodeURIComponent(request.url()))) problems.push(`the words are in an address: ${request.url()}`); });
    return page;
  };
  const shot = (page, name) => page.screenshot({ path: path.join(dir, `${name}.png`), fullPage: true });
  const pia = await open({ width: 1440, height: 900 });
  await signIn(pia, 'pia@acme.test');

  // With the keyboard alone.
  await pia.getByRole('link', { name: 'Search', exact: true }).click();
  await pia.getByRole('heading', { name: 'What you can search for' }).waitFor();
  await accessible(pia, 'the page before a search');
  await shot(pia, '1-start');
  const box = pia.getByRole('searchbox', { name: 'Words to search for' });
  await reach(pia, box, 'the search box');
  await pia.keyboard.type('meralco march');
  await pia.keyboard.press('Enter');
  const results = pia.getByRole('region', { name: /results?$/i });
  await pia.getByRole('heading', { name: '2 results' }).waitFor();
  check(new URL(pia.url()).pathname + new URL(pia.url()).search === '/search', 'the address says nothing of what was typed');
  const bill = results.getByRole('listitem').filter({ hasText: 'Meralco bill, March 2026' });
  check((await bill.locator('mark').allTextContents()).join() === 'Meralco,March' && await bill.getByText('Page 2').count() === 1, 'where the file has them too is shown, though the title has the words');
  const payment = results.getByRole('listitem').filter({ hasText: 'Meralco payment' });
  check((await payment.locator('mark').allTextContents()).join() === 'Meralco,March', 'the words in the file are marked');
  check(await payment.getByText('Page 1').count() === 1, 'the page they are on is named');
  await accessible(pia, 'the results');
  await shot(pia, '2-results');

  // Counts and choices are of what she can open.
  await pia.getByLabel('Folder', { exact: true }).click();
  const offered = await pia.getByRole('option').allTextContents();
  check(offered.join() === 'Every Folder,Payables (1),Receipts (1)', `the Folders with results, counted: ${offered}`);
  await accessible(pia, 'the list of Folders', '[role=listbox]');
  await pia.getByRole('option', { name: 'Payables (1)' }).click();
  await pia.getByRole('heading', { name: '1 result', exact: true }).waitFor();
  await pia.waitForFunction(() => document.activeElement?.getAttribute('role') === 'combobox');
  check(true, 'the focus stays on the filter');
  await pia.getByRole('button', { name: 'Clear filters' }).click();
  await pia.getByRole('heading', { name: '2 results' }).waitFor();
  await pia.waitForFunction(() => document.activeElement?.id === 'results-title');
  check(true, 'the focus goes to the results');

  // A TIN without its dashes, on the second page of the bill.
  await box.fill('000101528000'); await pia.keyboard.press('Enter');
  await pia.getByRole('heading', { name: '1 result', exact: true }).waitFor();
  check(await results.locator('mark').textContent() === '000-101-528-000' && await results.getByText('Page 2').count() === 1, 'the TIN is found as it is written, on page 2');
  await shot(pia, '3-tin');

  // "OR" is a Document type, unless she means the word.
  await box.fill('OR'); await pia.keyboard.press('Enter');
  await results.getByText('was read as the Document type').waitFor();
  check(await results.getByRole('link', { name: 'Meralco payment, 8 April 2026' }).count() === 1, 'OR finds receipts');
  await shot(pia, '4-read-as');
  await pia.getByRole('button', { name: 'Search for the word instead' }).click();
  await results.getByRole('link', { name: 'Rent or purchase of the generator' }).waitFor();
  check(await results.getByText('was read as').count() === 0, 'the word is looked for instead');

  // A Folder closed to her: as if nothing were there.
  await box.fill('secretproject'); await pia.keyboard.press('Enter');
  await pia.getByRole('heading', { name: 'No Document matches' }).waitFor();
  check((await pia.content()).includes('Board only') === false, 'the closed Folder is not named');
  await accessible(pia, 'a search that finds nothing');
  await shot(pia, '5-nothing');

  // Older Versions are looked in only when she asks for them.
  await box.fill('basement parking'); await pia.keyboard.press('Enter');
  await pia.getByText('Older Versions are not looked in unless you include them.').waitFor();
  const older = pia.getByRole('checkbox', { name: 'Include older Versions' });
  await older.focus(); await pia.keyboard.press('Space');
  await pia.getByRole('heading', { name: '1 result', exact: true }).waitFor();
  check(await results.getByText('Withdrawn, Version 1, page 2').count() === 1, 'the older Version and its page are named');
  check(await older.isChecked() && await older.evaluate((el) => el === document.activeElement), 'the switch stays on, and keeps the focus');
  await accessible(pia, 'older Versions included');
  await shot(pia, '5b-older');
  await pia.keyboard.press('Space');
  await pia.getByRole('heading', { name: 'No Document matches' }).waitFor();
  check(true, 'and without them it is not found again');

  // "Renta" finds what says "rent", and the page says so (W9.4).
  await box.fill('renta generator'); await pia.keyboard.press('Enter');
  await results.getByText('“renta” also finds “rent”, “lease”.').waitFor();
  check((await results.locator('mark').allTextContents()).join() === 'rent' && await results.getByRole('link', { name: 'Rent or purchase of the generator' }).count() === 1, 'a word finds the other language');
  await accessible(pia, 'the other language');
  await shot(pia, '5c-renta');
  // A page of its file was hard to read, which the Document says.
  await results.getByRole('link', { name: 'Rent or purchase of the generator' }).click();
  await pia.getByText('Search misses words on page 1.').waitFor();
  check(await pia.getByRole('link', { name: 'How to scan paper' }).count() === 1, 'what to do about it is one click away');
  await accessible(pia, 'a file that was hard to read');
  await shot(pia, '5d-hard-to-read');
  await pia.goBack();
  // A typing mistake: what was meant, with the keyboard.
  await box.fill('meralko march'); await pia.keyboard.press('Enter');
  const meant = pia.getByRole('button', { name: 'meralco march' });
  await meant.waitFor();
  await accessible(pia, 'a typing mistake');
  await shot(pia, '5e-meant');
  await meant.focus(); await pia.keyboard.press('Enter');
  await pia.getByRole('heading', { name: '2 results' }).waitFor();
  check(await box.inputValue() === 'meralco march', 'the box says what was looked for');
  // While she types, the titles that have the words so far (W14.8).
  const suggested = pia.getByRole('list', { name: 'Documents with this in the title' });
  await box.fill(''); await box.pressSequentially('takeov');
  await pia.waitForResponse((response) => response.url().endsWith('/search/suggestions'));
  await box.pressSequentially(' ');
  await box.fill(''); await box.pressSequentially('merA');
  await suggested.waitFor();
  check((await suggested.getByRole('link').allTextContents()).map((text) => text.split(/Invoice|Payment R/)[0]).join() === 'Meralco payment, 8 April 2026,Meralco bill, March 2026', 'only what she can open is suggested, the newest first');
  await accessible(pia, 'the suggestions');
  await shot(pia, '5f-suggested');
  await pia.keyboard.press('ArrowDown'); await pia.keyboard.press('ArrowDown'); await pia.keyboard.press('ArrowDown');
  check(await box.evaluate((el) => el === document.activeElement), 'the arrows go through the list and back to the box');
  await pia.keyboard.press('ArrowUp'); await pia.keyboard.press('Escape');
  await suggested.waitFor({ state: 'detached' });
  check(await box.inputValue() === 'merA' && await box.evaluate((el) => el === document.activeElement), 'Escape closes it and leaves what she typed');
  await box.pressSequentially('l');
  await suggested.waitFor();
  await pia.keyboard.press('ArrowDown'); await pia.keyboard.press('Enter');
  await pia.waitForURL('**/documents/*');
  await pia.getByRole('heading', { name: 'Meralco payment, 8 April 2026' }).waitFor();
  check(true, 'and Enter on one opens it');
  await pia.goBack();
  await box.waitFor();

  // The one Document with this word is closed to her, and is not hinted at.
  await box.fill('takeovr'); await pia.keyboard.press('Enter');
  await pia.getByRole('heading', { name: 'No Document matches' }).waitFor();
  check(await pia.getByText('Did you mean').count() === 0, 'a closed word is not offered');

  // A question about a Contact, answered from the Facts she can open (W14.18).
  await box.fill('magkano ang renta ng Santos Bakery'); await pia.keyboard.press('Enter');
  const facts = pia.getByRole('region', { name: 'Facts true today' });
  await facts.waitFor();
  check((await facts.getByRole('listitem').getByText(/^PHP/).allTextContents()).join() === 'PHP 45,000.00', 'the rent of today is found, and nothing of the board');
  check(await facts.getByRole('link', { name: 'Meralco bill, March 2026' }).count() === 1 && await facts.getByText('Page 1 of v1').count() === 1, 'with the page that says it');
  await accessible(pia, 'a Fact that was found');
  await shot(pia, '5g-fact');
  await pia.getByRole('button', { name: 'More filters' }).click();
  await pia.getByRole('textbox', { name: 'Facts true on' }).fill('2020-05-01'); await pia.getByRole('button', { name: 'Apply filters' }).click();
  const then = pia.getByRole('region', { name: 'Facts true on May 1, 2020' });
  await then.getByText('PHP 30,000.00').waitFor();
  check(await then.getByText('PHP 45,000.00').count() === 0, 'and that of another day');
  await accessible(pia, 'the Facts of another day');
  await shot(pia, '5h-fact-then');
  await pia.getByRole('textbox', { name: 'Facts true on' }).fill('2019-05-01'); await pia.getByRole('button', { name: 'Apply filters' }).click();
  await pia.getByText('No Fact of that day answers this.').waitFor();
  await pia.getByRole('button', { name: 'Clear filters' }).click();
  await facts.waitFor();
  await pia.getByRole('button', { name: 'Fewer filters' }).click();

  // An amount that cannot be read is put right before anything is asked.
  await pia.getByRole('button', { name: 'More filters' }).click();
  await pia.getByLabel('Amount from').fill('much'); await pia.getByLabel('Amount from').press('Enter');
  await pia.getByText('Enter an amount, such as 1,234.50.').waitFor();
  await accessible(pia, 'a filter to put right');
  await pia.getByLabel('Amount from').fill('');
  check(true, 'a wrong amount is told');

  // More than a page, and Back from a Document.
  await box.fill('maynilad'); await pia.keyboard.press('Enter');
  await pia.getByRole('heading', { name: '25 results' }).waitFor();
  await pia.getByRole('button', { name: 'Next' }).click();
  await pia.getByText('21 to 25 of 25').waitFor();
  await results.getByRole('link').first().click();
  await pia.waitForURL('**/documents/**');
  await pia.goBack();
  await pia.getByText('21 to 25 of 25').waitFor();
  check(await box.inputValue() === 'maynilad', 'Back shows the results she left');
  await pia.reload();
  await pia.getByRole('heading', { name: 'What you can search for' }).waitFor();
  check(await box.inputValue() === '', 'a reload starts afresh');

  // The same on a phone.
  await pia.setViewportSize({ width: 375, height: 812 });
  await noScroll(pia, 'the page before a search, on a phone');
  await shot(pia, '6-phone-start');
  await box.pressSequentially('mer');
  await suggested.waitFor();
  await noScroll(pia, 'the suggestions, on a phone');
  await shot(pia, '6b-phone-suggested');
  await box.fill('meralco march'); await pia.keyboard.press('Enter');
  await pia.getByRole('heading', { name: '2 results' }).waitFor();
  await noScroll(pia, 'the results, on a phone');
  await shot(pia, '7-phone-results');
  await pia.getByRole('button', { name: 'Filters' }).click();
  await pia.getByLabel('Document type', { exact: true }).waitFor();
  await noScroll(pia, 'the filters, on a phone');
  await accessible(pia, 'the filters on a phone');
  await shot(pia, '8-phone-filters');

  await box.fill('renta ng Santos Bakery'); await pia.keyboard.press('Enter');
  await facts.waitFor();
  await noScroll(pia, 'a Fact, on a phone');
  await shot(pia, '8b-phone-fact');
  await box.fill('meralko march'); await pia.keyboard.press('Enter');
  await pia.getByRole('button', { name: 'meralco march' }).waitFor();
  await noScroll(pia, 'a typing mistake, on a phone');
  await shot(pia, '9-phone-meant');
  await box.fill('renta generator'); await pia.keyboard.press('Enter');
  await results.getByText('“renta” also finds').waitFor();
  await noScroll(pia, 'the other language, on a phone');
  await shot(pia, '10-phone-renta');
  await results.getByRole('link', { name: 'Rent or purchase of the generator' }).click();
  await pia.getByText('Search misses words on page 1.').waitFor();
  await noScroll(pia, 'a file that was hard to read, on a phone');
  await shot(pia, '11-phone-hard-to-read');

  await browser.close();
  if (problems.length > 0) throw new Error(`the browser reported: ${problems.join('\n')}`);
  console.log('all checks passed');
})().catch((error) => { console.error(error); process.exit(1); });
