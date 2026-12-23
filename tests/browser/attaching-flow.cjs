const { launch, settle, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the Documents on a Contact's and a Project's page (W6.4,
// D-180). The demo admin gives Permits its default Folder. Jose, Staff, reads
// what is linked to a Contact, under its years, and narrows it to one type;
// a paper in the admin's own Folder is neither shown nor counted. With the
// keyboard alone he attaches a file: told first what is missing, he chooses
// the type, which brings its Folder, and it is filed with its Link once it is
// checked. A program named .pdf is refused. One he may no longer file when
// the checks finish waits in his Inbox, and the page says so. He attaches one
// to a Project too. Vera, a Viewer, reads the list and has nothing to attach
// with. axe finds no serious issue, and the pages are read on a phone. Needs
// the web server and the scan worker on a fresh database with the demo seed;
// the check adds the people, the Folders and what is in them with `psql`.
// Usage: node tests/browser/attaching-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { accessible, reach, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-attaching-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const [finance, board] = ['01KC00000000000000000FDA01', '01KC00000000000000000FDA02'];
const santos = '01KC0000000000000000CNA001';
const fitout = '01KC0000000000000000PRA001';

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
  sql(`INSERT INTO folders (company_id, id, name, restricted) VALUES ('${company}', '${finance}', 'Finance', false), ('${company}', '${board}', 'Board', false)`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRA1' || CASE name WHEN 'Staff' THEN 1 ELSE 2 END, '${finance}', id,
              CASE name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
       FROM roles WHERE company_id = '${company}' AND name IN ('Staff', 'Viewer')`);
  sql(`INSERT INTO contacts (company_id, id, name, kind, supplier, created_by)
       SELECT '${company}', '${santos}', 'Santos Realty and Property Management', 'organisation', true, id FROM users WHERE email = 'demo@acme.test'`);
  sql(`INSERT INTO projects (company_id, id, name, code, status, created_by)
       SELECT '${company}', '${fitout}', 'Unit 3B fit-out', 'FO-26', 'active', id FROM users WHERE email = 'demo@acme.test'`);
  const papers = [
    [1, 'Lease of Unit 3B', 'contract', finance, '2026-02-01', 'L-2026-004'],
    [2, 'Official receipt for February rent, paid by check', 'payment_receipt', finance, '2026-02-05', 'OR 10023'],
    [3, 'Lease of Unit 3B, first term', 'contract', finance, '2023-02-01', 'L-2023-001'],
    [4, 'Board paper on the sale', 'contract', board, '2026-03-01', null],
  ];
  for (const [n, title, type, folder, day, reference] of papers) {
    const [document, version] = [`01KC0000000000000000DCA10${n}`, `01KC0000000000000000VRA10${n}`];
    sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id, document_date, reference)
         SELECT '${company}', '${document}', '${title}', u.id, 'filed', '${folder}', now(), t.id, '${day}', ${reference ? `'${reference}'` : 'NULL'}
         FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = '${type}' WHERE u.email = 'demo@acme.test'`);
    sql(`BEGIN;
      INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
        VALUES ('${company}', '${version}', (SELECT storage_folder || '/kA${n}' FROM companies WHERE id = '${company}'), repeat('a', 64), 10, 'application/pdf', 'scan.pdf');
      INSERT INTO versions (company_id, id, document_id, created_by) SELECT '${company}', '${version}', '${document}', id FROM users WHERE email = 'jose@acme.test';
      UPDATE version_states SET state = 'official' WHERE version_id = '${version}'; COMMIT`);
    sql(`INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, created_by)
         SELECT '${company}', '01KC0000000000000000MKA10${n}', '${document}', t.id, '${santos}', u.id
         FROM users u JOIN link_types t ON t.company_id = '${company}' AND t.name = '${type === 'contract' ? 'Contract of' : 'Receipt for'}' WHERE u.email = 'demo@acme.test'`);
  }

  const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-files-'));
  const file = (name, start) => {
    fs.writeFileSync(path.join(files, name), Buffer.concat([Buffer.from(start, 'latin1'), Buffer.alloc(20000, name)]));
    return path.join(files, name);
  };

  const b = await launch();
  console.log('screenshots in', dir);
  async function page(width = 1440, height = 900) {
    return (await b.newContext({ viewport: { width, height }, deviceScaleFactor: scale })).newPage();
  }
  const shot = (p, name) => p.screenshot({ path: `${dir}/${name}.png`, fullPage: true });
  const open = async (p, address) => { await p.goto(`${base}${address}`); await p.waitForLoadState('networkidle'); };
  const documents = (p) => p.getByRole('region', { name: 'Documents', exact: true });
  const focused = (locator) => locator.evaluate(e => e === document.activeElement);
  const choose = async (p, within, label, option) => {
    await within.getByLabel(label, { exact: true }).click();
    await p.getByRole('option', { name: option, exact: true }).click();
    await p.getByRole('listbox').waitFor({ state: 'hidden' });
  };
  const titles = (p) => documents(p).getByRole('listitem').getByRole('link').allTextContents();

  // 1. The admin gives Permits its Folder.
  const admin = await page();
  await signIn(admin, 'demo@acme.test');
  await open(admin, '/document-types');
  await admin.getByRole('navigation', { name: 'Document types', exact: true }).getByRole('link', { name: 'Permit / Licence' }).click();
  await admin.getByRole('heading', { name: 'Permit / Licence', level: 2 }).waitFor();
  const folder = admin.getByRole('combobox', { name: 'Default Folder' });
  check((await folder.textContent()).includes('None'), 'a type starts without a Folder');
  await folder.click();
  await admin.getByRole('option', { name: 'Finance', exact: true }).click();
  await admin.locator('output', { hasText: 'Default Folder saved.' }).waitFor();
  check((await folder.textContent()).includes('Finance'), 'the choice is saved at once');
  await accessible(admin, 'the type with its Folder');
  await shot(admin, '01-default-folder');

  // 2. Jose reads what is linked to the Contact.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  await open(jose, `/contacts/${santos}`);
  check(JSON.stringify(await titles(jose)) === JSON.stringify([papers[1][1], papers[0][1], papers[2][1]]), 'his three Documents, newest first');
  check(await documents(jose).getByText('3 Documents, newest first.').isVisible(), 'counted without the one he cannot open');
  check(!(await jose.content()).includes('Board'), 'nothing says there is another');
  for (const year of ['2026', '2023']) await documents(jose).getByRole('heading', { name: year, exact: true }).waitFor();
  await accessible(jose, 'a Contact with Documents');
  await shot(jose, '02-contact');
  await choose(jose, documents(jose), 'Show', 'Contract / Agreement (2)');
  await settle(jose);
  check((await titles(jose)).length === 2 && jose.url().includes('type='), 'narrowed to one type, which the address keeps');
  await jose.reload(); await jose.waitForLoadState('networkidle');
  check((await titles(jose)).length === 2, 'and the page comes back the same');
  await choose(jose, documents(jose), 'Show', 'Every type');
  await settle(jose);
  check((await titles(jose)).length === 3, 'every type again');

  // 3. He attaches a permit, with the keyboard alone, from the top of the
  // page: not every browser goes round to it from the end.
  await jose.reload(); await jose.waitForLoadState('networkidle');
  await reach(jose, documents(jose).getByRole('button', { name: 'Attach a file' }));
  await jose.keyboard.press('Enter');
  const form = documents(jose).getByRole('region', { name: 'Attach a file' });
  check(await focused(form.getByLabel('File', { exact: true })), 'focus starts at the file');
  await reach(jose, form.getByRole('button', { name: 'Attach', exact: true }));
  await jose.keyboard.press('Enter');
  await form.getByText('Choose a file.').waitFor();
  check(await focused(form.getByLabel('File', { exact: true })), 'what is missing is said, and focus goes to the first');
  check(await form.locator('[aria-invalid=true]').count() === 4, 'each of the four');
  await accessible(jose, 'the form with what is missing');
  await shot(jose, '03-missing');
  await form.getByLabel('File', { exact: true }).setInputFiles(file('Fire safety certificate 2026.pdf', '%PDF-1.7\n'));
  const pick = async (label, text) => {
    await reach(jose, form.getByLabel(label, { exact: true }));
    await jose.keyboard.press('Enter');
    await jose.getByRole('listbox').waitFor();
    // The list takes what is typed once one of its options has the focus.
    await jose.waitForFunction(() => document.activeElement?.getAttribute('role') === 'option');
    await jose.keyboard.type(text);
    await jose.waitForFunction((start) => document.activeElement?.textContent.startsWith(start), text);
    await jose.keyboard.press('Enter');
    await jose.getByRole('listbox').waitFor({ state: 'hidden' });
  };
  await pick('Document type', 'Permit');
  await form.getByLabel('Folder', { exact: true }).filter({ hasText: 'Finance' }).waitFor();
  check(true, 'the type brings its Folder');
  check(await form.getByText('Filed as Official.').isVisible(), 'and says how it is filed');
  await pick('How it belongs', 'Permit');
  await shot(jose, '04-filled-in');
  await reach(jose, form.getByRole('button', { name: 'Attach', exact: true }));
  await jose.keyboard.press('Enter');
  await documents(jose).getByText('Fire safety certificate 2026.pdf was filed.').waitFor({ timeout: 30000 });
  check((await titles(jose)).includes('Fire safety certificate 2026.pdf'), 'once checked it is in the list');
  check(await documents(jose).getByText('4 Documents, newest first.').isVisible(), 'and counted');
  check(await focused(documents(jose).getByRole('button', { name: 'Attach a file' })), 'focus is back at the button');
  await accessible(jose, 'the page with the new Document');
  await shot(jose, '05-filed');
  const filed = sql(`SELECT id FROM documents WHERE company_id = '${company}' AND title = 'Fire safety certificate 2026.pdf' AND status = 'filed' AND folder_id = '${finance}'`);
  await open(jose, `/documents/${filed}`);
  await jose.getByRole('region', { name: /^Contacts and / }).getByRole('link', { name: 'Santos Realty and Property Management' }).waitFor();
  check(true, 'the Document has its Link');

  // 4. A refused file, and one he may no longer file.
  const attach = async (name, start, folder) => {
    await documents(jose).getByRole('button', { name: 'Attach a file' }).click();
    await form.getByLabel('File', { exact: true }).setInputFiles(file(name, start));
    await choose(jose, form, 'Document type', 'Permit / Licence');
    await choose(jose, form, 'How it belongs', 'About');
    await choose(jose, form, 'Folder', folder);
    await form.getByRole('button', { name: 'Attach', exact: true }).click();
  };
  await open(jose, `/contacts/${santos}`);
  await attach('Permit.pdf', 'MZ\x90\x00', 'Finance');
  await documents(jose).getByText('Not filed.').waitFor({ timeout: 30000 });
  await accessible(jose, 'a refused file');
  await shot(jose, '06-refused');
  // The right goes between the moment he sends it and the end of the check.
  await jose.route('**/uploads/*/complete', async (route) => {
    sql(`UPDATE folder_grants SET level = 'view' WHERE company_id = '${company}' AND folder_id = '${finance}'`);
    await route.continue();
  });
  await attach('Sanitary permit.pdf', '%PDF-1.7\n', 'Finance');
  await documents(jose).getByText('It could not be filed here any more').waitFor({ timeout: 30000 });
  await accessible(jose, 'a file that waits in the Inbox');
  await shot(jose, '07-in-the-inbox');
  await documents(jose).getByRole('link', { name: 'your Inbox' }).click();
  await jose.waitForURL('**/inbox?item=*');
  await jose.getByText('Sanitary permit.pdf').first().waitFor();
  check(true, 'the page leads to it');
  await jose.unroute('**/uploads/*/complete');
  sql(`UPDATE folder_grants SET level = 'contribute' WHERE company_id = '${company}' AND folder_id = '${finance}' AND id LIKE '%GRA11'`);

  // 5. A Project's page, on a phone.
  await jose.setViewportSize({ width: 390, height: 844 });
  await open(jose, `/projects/${fitout}`);
  check(await documents(jose).getByText('None yet.').isVisible(), 'a Project without Documents says so');
  await attach('As-built drawing.pdf', '%PDF-1.7\n', 'Finance');
  await documents(jose).getByText('As-built drawing.pdf was filed.').waitFor({ timeout: 30000 });
  await noScroll(jose, 'a Project’s page');
  await accessible(jose, 'a Project with a Document');
  await shot(jose, '08-project-phone');
  await open(jose, `/contacts/${santos}`);
  await documents(jose).getByRole('button', { name: 'Attach a file' }).click();
  await noScroll(jose, 'a Contact’s page with the form');
  await shot(jose, '09-contact-phone');

  // 6. Vera reads, and attaches nothing.
  const vera = await page();
  await signIn(vera, 'vera@acme.test');
  await open(vera, `/contacts/${santos}`);
  check((await titles(vera)).length === 4, 'a Viewer reads the list');
  check(await vera.getByRole('button', { name: 'Attach a file' }).count() === 0, 'and has nothing to attach with');
  check(!(await vera.content()).includes('Sanitary permit'), 'nor hears of his files');
  await accessible(vera, 'the page for a Viewer');
  await shot(vera, '10-viewer');

  await b.close();
  fs.rmSync(files, { recursive: true });
  console.log('all checks passed');
})().catch(e => { console.error(e); process.exit(1); });
