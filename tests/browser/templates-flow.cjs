const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of Documents made from a template (W14.10, D-217). The demo
// admin files a Word letter with places in it as Official. From a Contact's
// page Jose, Staff, opens the templates, reads how one is made, chooses the
// letter and is told of a place nobody knows. What is missing is said, and
// the form asks for the Project too. The letter is made by the scan worker
// and stands on the Contact's page as a Draft, with the right names in the
// file itself. Vera, a Viewer, has nothing of it. axe finds no serious issue,
// and the pages are read on a phone. Needs the web server and the scan worker
// on a fresh database with the demo seed; the check adds the people, the
// Folder and what a reader would find in the template with `psql`.
// Usage: node tests/browser/templates-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { accessible, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-templates-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const finance = '01KC00000000000000000FDA01';
const santos = '01KC0000000000000000CNA001';
const fitout = '01KC0000000000000000PRA001';
const letter = path.join(__dirname, '../files/templates/demand-letter.docx');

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
  sql(`INSERT INTO folders (company_id, id, name, restricted) VALUES ('${company}', '${finance}', 'Finance', false)`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRA1' || CASE name WHEN 'Staff' THEN 1 ELSE 2 END, '${finance}', id,
              CASE name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
       FROM roles WHERE company_id = '${company}' AND name IN ('Staff', 'Viewer')`);
  sql(`INSERT INTO contacts (company_id, id, name, kind, supplier, address, created_by)
       SELECT '${company}', '${santos}', 'Santos & Sons Realty', 'organisation', true, E'2F Rizal Building\\nMakati City', id FROM users WHERE email = 'demo@acme.test'`);
  sql(`INSERT INTO projects (company_id, id, name, code, status, created_by)
       SELECT '${company}', '${fitout}', 'Unit 3B fit-out', 'FO-26', 'active', id FROM users WHERE email = 'demo@acme.test'`);

  const b = await launch();
  console.log('screenshots in', dir);
  async function page(width = 1440, height = 900) {
    return (await b.newContext({ viewport: { width, height }, deviceScaleFactor: scale })).newPage();
  }
  const shot = (p, name) => p.screenshot({ path: `${dir}/${name}.png`, fullPage: true });
  const open = async (p, address) => { await p.goto(`${base}${address}`); await p.waitForLoadState('networkidle'); };
  const documents = (p) => p.getByRole('region', { name: 'Documents', exact: true });
  const choose = async (p, label, option, within = p) => {
    await within.getByLabel(label, { exact: true }).click();
    await p.getByRole('option', { name: option, exact: true }).click();
    await p.getByRole('listbox').waitFor({ state: 'hidden' });
  };

  // 1. The admin sends the letter, which is checked and filed as any other.
  const admin = await page();
  await signIn(admin, 'demo@acme.test');
  await open(admin, '/templates');
  await admin.getByText('No template yet that you can open.').waitFor();
  await accessible(admin, 'no templates yet');
  await shot(admin, '01-none-yet');
  await open(admin, `/contacts/${santos}`);
  await documents(admin).getByRole('button', { name: 'Attach a file' }).click();
  await documents(admin).getByLabel('File', { exact: true }).setInputFiles(letter);
  await choose(admin, 'Document type', 'Contract / Agreement', documents(admin));
  await choose(admin, 'How it belongs', 'About', documents(admin));
  await choose(admin, 'Folder', 'Finance', documents(admin));
  await documents(admin).getByRole('button', { name: 'Attach', exact: true }).click();
  await documents(admin).getByText('demand-letter.docx was filed.').waitFor({ timeout: 30000 });
  const template = sql(`SELECT id FROM documents WHERE company_id = '${company}' AND title = 'demand-letter.docx'`);
  const version = sql(`SELECT id FROM versions WHERE document_id = '${template}'`);
  sql(`DELETE FROM document_links WHERE document_id = '${template}'`);
  sql(`UPDATE documents SET title = 'Demand letter' WHERE id = '${template}'`);
  sql(`UPDATE version_states SET state = 'official' WHERE version_id = '${version}' AND state = 'draft'`);
  // What the reader finds in it, whether or not one runs here.
  const words = '{{today}} {{contact.name}} {{contact.address}} TIN {{contact.tin}} Dear {{contact.name}}, {{project.name}} ({{ Project.Code }}) {{company.name}} {{our ref}}';
  sql(`INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ('${company}', '${version}', 'read', 1, 1)
       ON CONFLICT (company_id, version_id) DO UPDATE SET state = 'read', pages = 1, pages_done = 1, reason = NULL`);
  sql(`INSERT INTO page_texts (company_id, version_id, page, body, read_from) VALUES ('${company}', '${version}', 1, '${words}', 'file') ON CONFLICT DO NOTHING`);
  await open(admin, `/documents/${template}`);
  check(await admin.getByRole('link', { name: 'Make a Document from it' }).isVisible(), 'the Document’s own page offers it');
  await accessible(admin, 'a Document that is a template');
  await shot(admin, '02-the-template');

  // 2. Jose comes from the Contact.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  await open(jose, `/contacts/${santos}`);
  await documents(jose).getByRole('link', { name: 'From a template' }).click();
  await jose.getByRole('heading', { name: 'Templates', level: 1 }).waitFor();
  await jose.getByText('Asks for one Contact and one Project · in Finance').waitFor();
  await accessible(jose, 'the templates');
  await shot(jose, '03-templates');
  await jose.getByRole('link', { name: 'Demand letter' }).click();
  await jose.getByRole('heading', { name: 'Make a Document from Demand letter' }).waitFor();
  await jose.getByText('{{ourref}} is no place we know').waitFor();
  check(await jose.getByLabel('Contact', { exact: true }).inputValue() === 'Santos & Sons Realty', 'the Contact came along');
  await jose.getByRole('button', { name: 'Make the Document' }).click();
  await jose.getByText('Give the new Document a name.').waitFor();
  check(await jose.locator('[aria-invalid=true]').count() === 6, 'all that is missing is said at once');
  await accessible(jose, 'the form with what is missing');
  await shot(jose, '04-missing');
  await choose(jose, 'How it belongs to the Contact', 'About');
  await jose.getByLabel('Project', { exact: true }).fill('fit-out');
  await jose.waitForFunction(() => [...document.querySelectorAll('datalist option')].some((option) => /Unit 3B fit-out/.test(option.value)));
  await jose.getByLabel('Project', { exact: true }).fill(await jose.locator('datalist option').first().evaluate((option) => option.value));
  await choose(jose, 'How it belongs to the Project', 'About');
  await jose.getByLabel('Name of the new Document', { exact: true }).fill('Demand letter, Santos');
  await choose(jose, 'Document type', 'Contract / Agreement');
  await choose(jose, 'Folder', 'Finance');
  await shot(jose, '05-filled-in');
  await jose.getByRole('button', { name: 'Make the Document' }).click();
  await jose.waitForURL(`**/contacts/${santos}`);
  await documents(jose).getByRole('link', { name: 'Demand letter, Santos', exact: true }).waitFor({ timeout: 30000 });
  await accessible(jose, 'the Contact with the letter');
  await shot(jose, '06-made');

  // 3. What was made.
  await documents(jose).getByRole('link', { name: 'Demand letter, Santos', exact: true }).click();
  await jose.getByRole('heading', { name: 'Demand letter, Santos', level: 1 }).waitFor();
  check(await jose.getByText('No Official version').isVisible(), 'it is a Draft');
  await jose.getByText('from the template “Demand letter”').waitFor();
  await shot(jose, '07-the-letter');
  const made = jose.url().split('/').pop();
  const [name, download] = await Promise.all([
    jose.waitForEvent('download').then(async (d) => [d.suggestedFilename(), await d.path()]),
    jose.getByRole('link', { name: /^Download/ }).first().click(),
  ]).then(([d]) => d);
  check(name.endsWith('.docx'), 'a Word file');
  const says = execFileSync('python3', ['-I', '-c', 'import sys,zipfile;print(zipfile.ZipFile(sys.argv[1]).read("word/document.xml").decode())', download]).toString();
  for (const part of ['Santos &amp; Sons Realty', '2F Rizal Building', 'Makati City', '__________', 'Unit 3B fit-out', 'FO-26', '{{our ref}}']) {
    check(says.includes(part), `the file says ${part}`);
  }
  check(!says.includes('contact.') && !says.includes('{{today}}'), 'and no place is left');
  check(sql(`SELECT count(*) FROM upload_templates`) === '0', 'nothing of the values is kept beside it');
  check(sql(`SELECT count(*) FROM document_links WHERE document_id = '${made}'`) === '2', 'both Links are there');

  // 4. On a phone.
  await jose.setViewportSize({ width: 390, height: 844 });
  await open(jose, `/templates?project=${fitout}`);
  await noScroll(jose, 'the templates');
  await shot(jose, '08-templates-phone');
  await jose.getByRole('link', { name: 'Demand letter', exact: true }).click();
  await jose.getByRole('heading', { name: 'Make a Document from Demand letter' }).waitFor();
  await noScroll(jose, 'the form');
  await accessible(jose, 'the form on a phone');
  await shot(jose, '09-form-phone');

  // 5. A Viewer may not download, so nothing is offered.
  const vera = await page();
  await signIn(vera, 'vera@acme.test');
  await open(vera, `/documents/${template}`);
  check(await vera.getByRole('link', { name: 'Make a Document from it' }).count() === 0, 'a Viewer is offered none');
  check((await vera.goto(`${base}/templates`)).status() === 403, 'nor given the page');

  await b.close();
  console.log('all checks passed');
})().catch(e => { console.error(e); process.exit(1); });
