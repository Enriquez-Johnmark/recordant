const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of Links (W6.3, D-179). The demo admin adds a Link type,
// renames it and retires another. Jose, Staff, links the lease to a Contact
// with the keyboard alone, is told what is missing first, and then to a
// Project from the other list. He files a paper from the Inbox with two
// Links, one of them wrong at first. Vera, a Viewer, sees the Links and
// changes nothing; a deleted Contact stays on the Document, marked. The
// company calls Projects Matters, and every page does. axe finds no serious
// issue, and the pages are read on a phone. Needs the web server and the scan
// worker on a fresh database with the demo seed; the check adds the people,
// the Folder and what is linked with `psql`.
// Usage: node tests/browser/links-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { accessible, reach, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-links-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const finance = '01KC00000000000000000FDK01';
const lease = '01KC0000000000000000DCK101';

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
  sql(`UPDATE companies SET project_word = 'Matter', project_words = 'Matters' WHERE id = '${company}'`);
  sql(`INSERT INTO folders (company_id, id, name) VALUES ('${company}', '${finance}', 'Finance')`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRK1' || CASE name WHEN 'Staff' THEN 1 ELSE 2 END, '${finance}', id,
              CASE name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
       FROM roles WHERE company_id = '${company}' AND name IN ('Staff', 'Viewer')`);
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
       SELECT '${company}', '${lease}', 'Lease of Unit 3B', u.id, 'filed', '${finance}', now(), t.id
       FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract'
       WHERE u.email = 'demo@acme.test'`);
  sql(`BEGIN;
    INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
      VALUES ('${company}', '01KC0000000000000000VRK100', (SELECT storage_folder || '/kL1' FROM companies WHERE id = '${company}'), repeat('a', 64), 10, 'application/pdf', 'scan.pdf');
    INSERT INTO versions (company_id, id, document_id, created_by) SELECT '${company}', '01KC0000000000000000VRK100', '${lease}', id FROM users WHERE email = 'jose@acme.test';
    UPDATE version_states SET state = 'official' WHERE version_id = '01KC0000000000000000VRK100'; COMMIT`);
  sql(`INSERT INTO contacts (company_id, id, name, kind, created_by)
       SELECT '${company}', '01KC0000000000000000CNK00' || n, name, 'organisation', (SELECT id FROM users WHERE email = 'demo@acme.test')
       FROM (VALUES (1, 'Santos Hardware'), (2, 'Santos Realty and Property Management Corporation of Quezon City')) AS c (n, name)`);
  sql(`INSERT INTO projects (company_id, id, name, code, status, created_by)
       SELECT '${company}', '01KC0000000000000000PRK001', 'Santos v. Reyes', 'CV-2026-014', 'active', id FROM users WHERE email = 'demo@acme.test'`);

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function page(width = 1440, height = 900) {
    const context = await b.newContext({ viewport: { width, height }, deviceScaleFactor: scale });
    const p = await context.newPage();
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of (403|422)/.test(m.text()) && errs.push(m.text()));
    return p;
  }
  const shot = (p, name) => p.screenshot({ path: `${dir}/${name}.png`, fullPage: true });
  const open = async (p, document) => { await p.goto(`${base}/documents/${document}`); await p.waitForLoadState('networkidle'); };
  const links = (p) => p.getByRole('region', { name: 'Contacts and Matters', exact: true });
  const focused = (locator) => locator.evaluate(e => e === document.activeElement);
  const choose = async (p, within, label, option) => {
    await within.getByLabel(label, { exact: true }).click();
    await p.getByRole('option', { name: option, exact: true }).click();
    await p.getByRole('listbox').waitFor({ state: 'hidden' });
  };

  // 1. The admin's Link types.
  const admin = await page();
  await signIn(admin, 'demo@acme.test');
  await admin.getByRole('link', { name: 'Document types' }).click();
  await admin.getByRole('navigation', { name: 'Types' }).getByRole('link', { name: 'Link types' }).click();
  await admin.getByRole('heading', { name: 'Link types', level: 1 }).waitFor();
  const offered = admin.getByRole('list', { name: 'Link types', exact: true });
  check(await offered.getByRole('listitem').count() === 7, 'a company starts with seven Link types');
  check(await admin.getByText('For Contacts and Matters').count() === 7, 'said in its own word for Projects');
  check(await admin.getByRole('link', { name: 'Document types' }).first().getAttribute('aria-current') === 'page', 'the menu shows where this is');
  await accessible(admin, 'the Link types page');
  await admin.getByRole('button', { name: 'New link type' }).click();
  const made = admin.getByRole('region', { name: 'New link type' });
  check(await focused(made.getByLabel('Name')), 'focus starts in the name');
  await made.getByLabel('Name').fill('about');
  await made.getByRole('button', { name: 'Add type' }).click();
  await made.locator('[aria-invalid=true]').waitFor();
  await accessible(admin, 'the new type refused');
  await shot(admin, '01-type-taken');
  await made.getByLabel('Name').fill('Witness statement of');
  await made.getByLabel('Contacts', { exact: true }).uncheck(); await made.getByLabel('Matters').uncheck();
  await made.getByRole('button', { name: 'Add type' }).click();
  await made.getByText('Choose what').waitFor();
  await made.getByLabel('Contacts', { exact: true }).check();
  await made.getByRole('button', { name: 'Add type' }).click();
  await admin.locator('output', { hasText: 'added' }).waitFor();
  await admin.getByRole('button', { name: 'Rename Letter to or from' }).click();
  const renaming = admin.getByRole('region', { name: 'Rename Letter to or from' });
  await renaming.getByLabel('Name').fill('Letter of'); await admin.keyboard.press('Enter');
  await admin.locator('output', { hasText: 'renamed' }).waitFor();
  await admin.getByRole('button', { name: 'Retire Report on' }).click();
  await admin.getByText('Retired (1)').click();
  await admin.getByRole('button', { name: 'Bring back Report on' }).waitFor();
  check(await offered.getByRole('listitem').count() === 7, 'one more, and one fewer offered');
  await accessible(admin, 'the page with one retired');
  await shot(admin, '02-types');
  await admin.setViewportSize({ width: 390, height: 844 });
  await noScroll(admin, 'the Link types page');
  await shot(admin, '03-types-phone');

  // 2. Jose links the lease, with the keyboard alone.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  check((await jose.goto(`${base}/link-types`)).status() === 403, 'Link types are the admin’s');
  await open(jose, lease);
  await reach(jose, links(jose).getByRole('button', { name: 'Add link' }), 'Add link');
  await jose.keyboard.press('Enter');
  const form = jose.getByRole('region', { name: 'Add a link' });
  await form.waitFor();
  check(await focused(form.getByLabel('Link to')), 'the form opens with the focus on its first field');
  await reach(jose, form.getByRole('button', { name: 'Add', exact: true }), 'Add');
  await jose.keyboard.press('Enter');
  await form.locator('[aria-invalid=true]').first().waitFor();
  check(true, 'nothing chosen is refused, with what to choose');
  await accessible(jose, 'the form refused');
  await shot(jose, '04-refused');
  await form.getByLabel('How it belongs').focus();
  await jose.keyboard.press('Enter');
  await jose.getByRole('option', { name: 'Contract of' }).waitFor();
  check(await jose.getByRole('option', { name: 'Report on' }).count() === 0, 'a retired type is not offered');
  await accessible(jose, 'the types to choose from', '[role=listbox]');
  await jose.keyboard.type('Contract');
  // The menu goes to what was typed a moment later, and Enter takes where it is.
  await jose.locator('[role=option]:focus', { hasText: 'Contract of' }).waitFor();
  await jose.keyboard.press('Enter');
  await jose.getByRole('listbox').waitFor({ state: 'hidden' });
  // The focus comes back from the list a moment after it closed.
  await jose.waitForFunction(() => document.activeElement?.getAttribute('role') === 'combobox');
  await jose.keyboard.press('Tab');
  await jose.waitForFunction(() => document.activeElement?.matches('input[list]'));
  await jose.keyboard.type('sant');
  await jose.waitForFunction(() => document.querySelectorAll('datalist option').length === 2);
  await jose.keyboard.type('os realty and property management corporation of quezon city');
  // Not Enter in the box: some browsers take it for the list of names.
  await reach(jose, form.getByRole('button', { name: 'Add', exact: true }), 'Add with the Contact typed');
  await jose.keyboard.press('Enter');
  await jose.locator('output', { hasText: 'Link added.' }).waitFor();
  check(await links(jose).getByRole('link', { name: /Santos Realty/ }).isVisible(), 'the Contact is on the Document');
  check(await jose.getByText(/added the Link “Contract of” to Santos Realty/).isVisible(), 'and its Activity says so');

  // 3. And to a Matter, whose list is another.
  await links(jose).getByRole('button', { name: 'Add link' }).click();
  await choose(jose, form, 'How it belongs', 'Witness statement of');
  await choose(jose, form, 'Link to', 'Matter');
  check(/Such as/.test(await form.getByLabel('How it belongs').textContent()), 'a type that is only for Contacts is let go');
  await choose(jose, form, 'How it belongs', 'About');
  await form.getByLabel('Matter', { exact: true }).fill('nobody');
  await form.getByText('Nothing in Matters has this').waitFor();
  await form.getByLabel('Matter', { exact: true }).fill('cv-2026');
  await jose.waitForFunction(() => document.querySelectorAll('datalist option').length === 1);
  await form.getByLabel('Matter', { exact: true }).fill('Santos v. Reyes (CV-2026-014)');
  await accessible(jose, 'the form with a Matter chosen');
  await shot(jose, '05-form');
  await form.getByRole('button', { name: 'Add', exact: true }).click();
  await links(jose).getByRole('link', { name: 'Santos v. Reyes' }).waitFor();
  await accessible(jose, 'the Document with its Links');
  await shot(jose, '06-linked');
  await jose.setViewportSize({ width: 390, height: 844 });
  await links(jose).getByRole('button', { name: 'Add link' }).click();
  await noScroll(jose, 'the Document page with the form open');
  await shot(jose, '07-phone');
  await jose.keyboard.press('Escape');
  check(await form.count() === 0, 'Escape closes the form');
  await jose.setViewportSize({ width: 1440, height: 900 });

  // 4. Links chosen while filing.
  await jose.goto(`${base}/inbox`); await jose.waitForLoadState('networkidle');
  await jose.setInputFiles('[data-testid=upload-input]', path.join(__dirname, '../files/signed.pdf'));
  const filing = jose.getByRole('form', { name: /^File signed/ });
  await filing.waitFor({ timeout: 60000 });
  await filing.getByLabel('Document type').fill('Contract / Agreement'); await jose.keyboard.press('Tab');
  await filing.locator('#folder').click(); await jose.getByRole('option', { name: 'Finance' }).click();
  await filing.getByRole('button', { name: 'Add a link' }).click();
  const first = filing.getByRole('group', { name: 'Link 1' });
  check(await focused(first.getByLabel('Link to')), 'a new row takes the focus');
  await choose(jose, first, 'How it belongs', 'Contract of');
  await first.getByLabel('Contact', { exact: true }).fill('Santos Hardware');
  // Left before the list came, it is chosen all the same.
  await first.getByLabel('Contact', { exact: true }).blur();
  await filing.getByRole('button', { name: 'Add another link' }).click();
  await filing.getByRole('button', { name: 'Add another link' }).click();
  await filing.getByRole('button', { name: 'Remove link 2' }).click();
  check(await first.getByLabel('Contact', { exact: true }).inputValue() === 'Santos Hardware', 'taking a row out leaves the others as they were');
  const second = filing.getByRole('group', { name: 'Link 2' });
  await choose(jose, second, 'Link to', 'Matter');
  await choose(jose, second, 'How it belongs', 'About');
  await second.getByLabel('Matter', { exact: true }).fill('someone else');
  await filing.getByRole('button', { name: 'File document' }).click();
  await second.locator('[aria-invalid=true]').waitFor();
  check(await first.locator('[aria-invalid=true]').count() === 0, 'only the wrong Link is marked');
  check(sql(`SELECT count(*) FROM documents WHERE status = 'inbox'`) === '1', 'and nothing is filed');
  await accessible(jose, 'the filing panel with a Link refused');
  await second.scrollIntoViewIfNeeded(); await jose.screenshot({ path: `${dir}/08-filing.png` });
  await second.getByLabel('Matter', { exact: true }).fill('Santos v.');
  await jose.waitForFunction(() => [...document.querySelectorAll('datalist option')].some((option) => /CV-2026/.test(option.value)));
  await second.getByLabel('Matter', { exact: true }).fill('Santos v. Reyes (CV-2026-014)');
  await jose.setViewportSize({ width: 390, height: 844 });
  await noScroll(jose, 'the filing panel with Links');
  await jose.setViewportSize({ width: 1440, height: 900 });
  await filing.getByRole('button', { name: 'File document' }).click();
  await filing.waitFor({ state: 'detached' });
  const filed = sql(`SELECT id FROM documents WHERE status = 'filed' AND id <> '${lease}'`);
  await open(jose, filed);
  check(await links(jose).getByRole('link').count() === 2, 'the filed Document has both');

  // 5. A deleted Contact stays, marked; Vera reads and changes nothing.
  sql(`UPDATE contacts SET deleted_at = now(), deleted_by = (SELECT id FROM users WHERE email = 'demo@acme.test') WHERE id = '01KC0000000000000000CNK002'`);
  const vera = await page();
  await signIn(vera, 'vera@acme.test');
  await open(vera, lease);
  check(await links(vera).getByText(/^Deleted /).isVisible(), 'a deleted Contact is marked');
  check(await links(vera).getByRole('link').count() === 1, 'and leads nowhere');
  check(await links(vera).getByRole('button').count() === 0, 'a Viewer changes no Link');
  await accessible(vera, 'Vera’s page');
  await shot(vera, '09-vera');

  // 6. Removed.
  await open(jose, lease);
  await links(jose).getByRole('button', { name: /^Remove, Contract of Santos Realty/ }).click();
  await jose.locator('output', { hasText: 'Link removed.' }).waitFor();
  check(await focused(jose.getByRole('heading', { level: 1 })), 'after Remove the focus is on the title');
  check(await links(jose).getByText('Santos Realty').count() === 0, 'and the Contact is gone from the Document');

  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
