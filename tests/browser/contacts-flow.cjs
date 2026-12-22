const { chromium } = require('playwright');
const crypto = require('crypto');
// Browser check of Contacts (W6.1, D-163): Jose, Staff, adds a person with
// the keyboard alone, puts right what the form refuses, saves her shop
// though it has her TIN, and changes her after someone else did. Vera, a
// Viewer, sees her without her TIN and cannot find her by it. The demo
// admin imports a CSV file: one with a wrong heading, one with mistakes,
// each told by its row and column, then the corrected one, skipping who is
// already there; searches, filters and pages the list; deletes a Contact
// and restores it. axe runs on every page, and a phone shows them all
// without scrolling sideways. Needs the web
// server on a fresh database with the demo seed; the check adds Jose, Vera
// and Finance with `psql`.
// Usage: node tests/browser/contacts-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { accessible, reach } = require('./support/accessible.cjs');
const { slowly } = require('./support/slowly.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-contacts-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const finance = '01KC00000000000000000FDM01';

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

/** A CSV file as someone would have it on their computer. */
function csv(name, text) {
  const file = path.join(dir, name); fs.writeFileSync(file, text); return file;
}

(async () => {
  for (const [name, email, role] of [['Jose Reyes', 'jose@acme.test', 'Staff'], ['Vera Cruz', 'vera@acme.test', 'Viewer']]) {
    sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
         SELECT '${name}', '${email}', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test' ON CONFLICT DO NOTHING`);
    sql(`INSERT INTO memberships (company_id, user_id, role_id)
         SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = '${role}'
         WHERE u.email = '${email}' ON CONFLICT DO NOTHING`);
  }
  sql(`INSERT INTO folders (company_id, id, name) VALUES ('${company}', '${finance}', 'Finance')`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRM1' || CASE name WHEN 'Staff' THEN 1 ELSE 2 END, '${finance}', id,
              CASE name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
       FROM roles WHERE company_id = '${company}' AND name IN ('Staff', 'Viewer')`);

  const browser = await chromium.launch();
  const problems = [];
  const open = async (viewport) => {
    const context = await browser.newContext({ viewport, deviceScaleFactor: scale });
    const page = await context.newPage();
    page.on('pageerror', (error) => problems.push(String(error)));
    page.on('console', (message) => { if (message.type() === 'error' && !/status of (403|422)/.test(message.text())) problems.push(message.text()); });
    return page;
  };
  const shot = (page, name) => page.screenshot({ path: path.join(dir, `${name}.png`), fullPage: true });
  const noScroll = async (page, what) => check(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `${what} does not scroll sideways`);
  const desktop = { width: 1440, height: 900 };

  // Jose, Staff, adds the first one with the keyboard alone.
  const jose = await open(desktop);
  await signIn(jose, 'jose@acme.test');
  await jose.getByRole('link', { name: 'Contacts' }).click();
  await jose.getByRole('heading', { name: 'No Contacts yet' }).waitFor();
  check(await jose.getByRole('link', { name: 'Import from CSV' }).count() === 0, 'importing is not offered to Staff');
  await accessible(jose, 'the empty page');
  await reach(jose, jose.getByRole('button', { name: 'New Contact' }), 'New Contact');
  await jose.keyboard.press('Enter');
  await jose.waitForFunction(() => document.activeElement?.id === 'contact-name');
  check(true, 'focus starts in the name');
  await jose.keyboard.type('Ana Reyes');
  await reach(jose, jose.getByRole('button', { name: 'Add Contact' }), 'Add Contact');
  await jose.keyboard.press('Enter');
  await jose.getByText('Choose Organisation, Person or Government agency.').waitFor();
  check(true, 'a kind has to be chosen');
  await jose.getByRole('radio', { name: 'Person' }).focus();
  await jose.keyboard.press('Space');
  await jose.getByText('A person’s TIN is shown only to people who can change Contacts.').waitFor();
  await jose.keyboard.press('Tab'); await jose.keyboard.press('Space');
  check(await jose.getByRole('checkbox', { name: 'Client' }).isChecked(), 'Client is ticked with the keyboard');
  await reach(jose, jose.locator('#contact-tin'), 'TIN');
  await jose.keyboard.type('012-345');
  await reach(jose, jose.getByRole('button', { name: 'Add a contact person' }), 'Add a contact person');
  await jose.keyboard.press('Enter');
  await jose.waitForFunction(() => document.activeElement?.id === 'person-0-name');
  await jose.keyboard.type('Ben Cruz'); await jose.keyboard.press('Tab'); await jose.keyboard.type('Assistant');
  await jose.keyboard.press('Tab'); await jose.keyboard.type('ben@');
  await slowly(jose, async () => {
    await jose.keyboard.press('Enter');
    await jose.waitForFunction(() => document.activeElement?.id === 'contact-tin');
  });
  check(true, 'focus goes to the first thing to put right');
  check((await jose.getByRole('alert').allTextContents()).length === 2, 'each problem is said by its field');
  await accessible(jose, 'the form with its errors');
  await shot(jose, '01-form-errors');
  await jose.locator('#contact-tin').fill('012-345-678-000');
  await jose.locator('#person-0-email').fill('ben@example.test');
  await jose.locator('#contact-address').fill('12 Mabini St, Diliman\nQuezon City');
  await jose.locator('#contact-phone').fill('0917 555 0100');
  await jose.getByRole('button', { name: 'Add Contact' }).click();
  await jose.getByRole('heading', { name: 'Ana Reyes', level: 1 }).waitFor();
  await jose.getByText('Contact added.').waitFor();
  await jose.getByText('012-345-678-00000').waitFor();
  await jose.locator('#activity-entries').getByText('added it').waitFor();
  await accessible(jose, 'a Contact');
  await shot(jose, '02-contact');
  const ana = jose.url();

  // Her shop has the same TIN: a warning, then saved anyway.
  await jose.getByRole('link', { name: 'Back to Contacts' }).click();
  await jose.getByRole('button', { name: 'New Contact' }).click();
  await jose.locator('#contact-name').fill('Ana’s Shop');
  await jose.getByRole('radio', { name: 'Organisation' }).check();
  await jose.getByRole('checkbox', { name: 'Supplier' }).check();
  await jose.locator('#contact-tin').fill('012345678');
  await jose.getByRole('button', { name: 'Add Contact' }).click();
  await jose.getByText('The Contact “Ana Reyes” already has this TIN. Nothing was saved yet.').waitFor();
  await accessible(jose, 'the warning');
  await shot(jose, '03-already-there');
  await jose.getByRole('button', { name: 'Save anyway' }).click();
  await jose.getByRole('heading', { name: 'Ana’s Shop', level: 1 }).waitFor();
  check(true, 'one already there can be saved anyway');

  // A change, from a page someone else's save has overtaken.
  await jose.goto(ana);
  await jose.getByRole('button', { name: 'Edit' }).click();
  await jose.waitForFunction(() => document.activeElement?.id === 'contact-name');
  sql(`UPDATE contacts SET phone = '0999 000 0000', revision = revision + 1 WHERE company_id = '${company}' AND name = 'Ana Reyes'`);
  await jose.locator('#contact-phone').fill('0917 555 0111');
  await jose.getByRole('button', { name: 'Save Contact' }).click();
  await jose.getByText('Someone changed this Contact while you were editing, so nothing was saved.').waitFor();
  await jose.getByRole('button', { name: 'Start again from what is there now' }).click();
  await jose.waitForFunction(() => document.querySelector('#contact-phone')?.value === '0999 000 0000');
  await jose.locator('#contact-phone').fill('0917 555 0111');
  await jose.getByRole('button', { name: 'Save Contact' }).click();
  await jose.getByText('Contact saved.').waitFor();
  await jose.locator('#activity-entries').getByText('Phone: 0999 000 0000').waitFor();
  check(true, 'a change is told with its old and new values');
  await jose.getByRole('button', { name: 'Edit' }).click();
  await jose.waitForFunction(() => document.activeElement?.id === 'contact-name');
  await jose.keyboard.press('Escape');
  await jose.waitForFunction(() => document.activeElement?.textContent === 'Edit');
  check(true, 'Escape closes the form and gives focus back');

  // Vera, a Viewer, sees her, and not her TIN.
  const vera = await open(desktop);
  await signIn(vera, 'vera@acme.test');
  await vera.goto(ana);
  await vera.getByText('On record. Only people who can change Contacts see a person’s TIN.').waitFor();
  check(!(await vera.content()).includes('01234567800000'), 'a person’s TIN is nowhere in a Viewer’s page');
  check(await vera.getByRole('button', { name: 'Edit' }).count() === 0, 'a Viewer is offered no changes');
  check(await vera.getByRole('heading', { name: 'Activity' }).count() === 0, 'a Viewer sees no history');
  await vera.goto(`${base}/contacts`);
  await vera.getByLabel('Name or TIN').fill('012-345-678-000');
  await vera.keyboard.press('Enter');
  await vera.getByText('1 Contact matches').waitFor();
  check(await vera.getByRole('link', { name: 'Ana Reyes' }).count() === 0, 'nor is she found by it');
  await shot(vera, '04-viewer-search');

  // The demo admin imports: a file with mistakes, then the corrected one.
  const demo = await open(desktop);
  await signIn(demo, 'demo@acme.test');
  await demo.goto(`${base}/contacts`);
  await demo.getByRole('link', { name: 'Import from CSV' }).click();
  await demo.getByRole('heading', { name: 'Import Contacts' }).waitFor();
  const [download] = await Promise.all([demo.waitForEvent('download'), demo.getByRole('link', { name: 'Download the template' }).click()]);
  const template = fs.readFileSync(await download.path(), 'utf8');
  check(template.startsWith('\uFEFFName,Kind,Client') && template.trim().split('\n').length === 1, 'the template is the headings');
  const rows = Array.from({ length: 60 }, (_, n) => `"Shop ${n + 1}, Inc.",Organisation,Yes,,${100000001 + n}000,"${n + 1} Rizal St",shop${n + 1}@example.test,,Liza Tan,Owner,,`);
  const good = `${template}${rows.join('\r\n')}\r\nANA REYES,Person,,,,,,,,,,\r\n`;
  await demo.getByTestId('contacts-csv').setInputFiles(csv('notes.csv', 'Name,Notes\nAna,x\n'));
  await demo.getByText('“Notes” in row 1 is not a heading from the template.').waitFor();
  await slowly(demo, async () => {
    await demo.getByTestId('contacts-csv').setInputFiles(csv('contacts.csv', good.replace('100000003000', '12345').replace('shop5@example.test', 'shop5').replace('ANA REYES,Person', 'ANA REYES,Human')));
    await demo.waitForFunction(() => document.activeElement?.id === 'result-title');
  });
  await demo.getByText('3 of 61 rows have something to put right').waitFor();
  check(true, 'focus goes to what was found');
  check((await demo.locator('tbody tr').allTextContents()).map((row) => row.replace(/^(\d+)(TIN|Email|Kind).*/, '$1 $2')).join() === '4 TIN,6 Email,62 Kind', 'each mistake has its row and column');
  await accessible(demo, 'a file with mistakes');
  await shot(demo, '05-import-problems');
  await demo.getByTestId('contacts-csv').setInputFiles(csv('contacts.csv', good));
  await demo.getByText('A Contact is already named “Ana Reyes”.').waitFor();
  check(await demo.getByRole('button', { name: 'Import 61 Contacts' }).isDisabled(), 'nothing is imported before the choice');
  await accessible(demo, 'a file with one already there');
  await reach(demo, demo.getByRole('radio', { name: /^Skip/ }), 'Skip');
  await demo.keyboard.press('Space');
  await shot(demo, '06-import-ready');
  await reach(demo, demo.getByRole('button', { name: 'Import 60 Contacts' }), 'Import 60 Contacts');
  await demo.keyboard.press('Enter');
  await demo.getByText('60 Contacts imported. 1 skipped: already there.').waitFor();
  await demo.getByText('62 Contacts', { exact: true }).waitFor();
  await accessible(demo, 'the list');
  await shot(demo, '07-list');
  await demo.getByRole('link', { name: 'Next' }).click();
  await demo.getByText('51 to 62 of 62').waitFor();
  await demo.getByLabel('Name or TIN').fill('ben cruz');
  await demo.getByRole('button', { name: 'Search' }).click();
  await demo.getByText('1 Contact matches').waitFor();
  check(await demo.locator('table').getByRole('link').allTextContents().then((names) => names.join()) === 'Ana Reyes', 'found by who to ask for');
  await demo.getByRole('button', { name: 'Clear search and filters' }).click();
  await demo.getByText('62 Contacts', { exact: true }).waitFor();
  await demo.getByLabel('Client or supplier').click();
  await demo.getByRole('option', { name: 'Suppliers' }).click();
  await demo.getByText('1 Contact matches').waitFor();
  check(new URL(demo.url()).search === '?role=supplier', 'what is asked for is in the address');

  // She deletes one, and brings it back.
  await demo.getByRole('link', { name: 'Ana’s Shop' }).click();
  await demo.getByRole('button', { name: 'Delete' }).click();
  await demo.waitForFunction(() => document.activeElement?.textContent === 'Delete Contact');
  await demo.keyboard.press('Enter');
  await demo.getByText('“Ana’s Shop” deleted. You can restore it from Deleted Contacts.').waitFor();
  await demo.getByRole('link', { name: 'Deleted Contacts' }).click();
  await demo.getByRole('heading', { name: 'Deleted Contacts' }).waitFor();
  await accessible(demo, 'the deleted ones');
  await shot(demo, '08-deleted');
  await demo.getByRole('button', { name: 'Restore Ana’s Shop' }).click();
  await demo.getByText('“Ana’s Shop” restored.').waitFor();

  // Everything again on a phone.
  await demo.setViewportSize({ width: 390, height: 844 });
  for (const [name, url] of [['09-phone-list', '/contacts?q=an'], ['10-phone-contact', new URL(ana).pathname], ['11-phone-import', '/contacts/import'], ['12-phone-deleted', '/contacts/deleted']]) {
    await demo.goto(`${base}${url}`); await demo.waitForLoadState('networkidle');
    if (url === '/contacts/import') {
      await demo.getByTestId('contacts-csv').setInputFiles(csv('contacts.csv', good));
      await demo.getByRole('button', { name: 'Import 61 Contacts' }).waitFor();
    }
    if (name === '10-phone-contact') { await demo.getByRole('button', { name: 'Edit' }).click(); await demo.locator('#contact-name').waitFor(); }
    await noScroll(demo, name); await accessible(demo, name); await shot(demo, name);
  }
  check(problems.length === 0, `no errors in the browser${problems.length ? `: ${problems.join(' | ')}` : ''}`);
  await browser.close();
  console.log(`screenshots in ${dir}`);
})().catch((error) => { console.error(error); process.exit(1); });
