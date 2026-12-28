const { launch, settle, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the same file twice in a company (W3.8, D-194). Jose,
// Staff, sends a file that is in a Folder he can open: the Inbox says so,
// names the Document and its Folder, and he uses that one instead, with the
// keyboard. The same file in the admin's own Folder is not named or hinted
// at. He files another copy all the same, and the managers of the Folder read
// that it was filed again. The admin moves one to Trash and reads, before
// deleting it, that a copy stays. A Version that repeats an earlier one says
// so. axe finds no serious issue, and the pages are read on a phone.
// Needs the web server and the scan worker on a fresh database with the demo
// seed; the check adds the people and Folders with `psql`.
// Usage: node tests/browser/duplicates-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-duplicates-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const [finance, board] = ['01KC00000000000000000FDA01', '01KC00000000000000000FDA02'];
const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-same-'));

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
function file(name, content) {
  fs.writeFileSync(path.join(files, name), `%PDF-1.7\n${content}\n`);
  return path.join(files, name);
}

/** Sign in with the password and set up an authenticator (first sign-in). */
async function signIn(p, email) {
  await p.goto(`${base}/login`);
  await p.fill('#email', email); await p.fill('#password', password);
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
}

(async () => {
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Jose Reyes', 'jose@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Staff'
       WHERE u.email = 'jose@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO folders (company_id, id, name, restricted) VALUES ('${company}', '${finance}', 'Finance', false), ('${company}', '${board}', 'Board', false)`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRA11', '${finance}', id, 'contribute' FROM roles WHERE company_id = '${company}' AND name = 'Staff'`);

  const b = await launch();
  console.log('screenshots in', dir);
  const page = async () => (await b.newContext({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: scale })).newPage();
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`, { fullPage: false });
  const phone = async (p, name) => {
    await p.setViewportSize({ width: 390, height: 844 });
    await noScroll(p, name); await shot(p, `${name}-phone`);
    await p.setViewportSize({ width: 1360, height: 860 });
  };
  const items = (p) => p.getByRole('list', { name: 'Inbox items' });
  const notice = (p) => p.getByRole('region', { name: 'This file is already in Recordant' });
  const send = async (p, name, content) => {
    await p.setInputFiles('[data-testid=upload-input]', file(name, content));
    const row = items(p).locator('li', { hasText: name });
    await row.getByText('Ready', { exact: true }).waitFor({ timeout: 30000 });
    await row.getByRole('link').click();
    await p.locator(`form[aria-label="File ${name}"]`).waitFor();
    return row;
  };
  const fileIt = async (p, name, title, folder) => {
    const form = p.locator(`form[aria-label="File ${name}"]`);
    await p.fill('#title', title);
    await p.fill('#document_type', 'Contract / Agreement');
    await p.click('#folder'); await p.getByRole('option', { name: folder, exact: true }).click();
    await form.getByRole('button', { name: 'File document' }).click();
    await form.waitFor({ state: 'detached' });
    return sql(`SELECT id FROM documents WHERE title = '${title}' AND status = 'filed'`);
  };

  // 1. The admin files a lease in Finance and a letter in their own Folder.
  const admin = await page();
  await signIn(admin, 'demo@acme.test');
  await send(admin, 'lease.pdf', 'the lease');
  check(await notice(admin).count() === 0, 'nothing is said of a file that is there once');
  const lease = await fileIt(admin, 'lease.pdf', 'Lease of Unit 3B', 'Finance');
  await send(admin, 'letter.pdf', 'the letter');
  await fileIt(admin, 'letter.pdf', 'Letter to the board', 'Board');

  // 2. Jose sends both. He reads of the one he can open, and of no other.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  const letter = await send(jose, 'my letter.pdf', 'the letter');
  check(await letter.getByText('Already in Recordant').count() === 0 && await notice(jose).count() === 0, 'nothing hints at one he cannot open');
  check(!(await jose.content()).includes('Letter to the board'), 'nor names it');
  const scan = await send(jose, 'scan 0412.pdf', 'the lease');
  await scan.getByText('Already in Recordant').waitFor();
  await notice(jose).getByRole('link', { name: 'Lease of Unit 3B' }).waitFor();
  await notice(jose).getByText('In Finance').waitFor();
  await shot(jose, 'already-there'); await phone(jose, 'already-there');

  // With the keyboard: he uses the one that is there.
  const use = notice(jose).getByRole('button', { name: 'Use the one that is there: Lease of Unit 3B' });
  await notice(jose).getByRole('link', { name: 'Lease of Unit 3B' }).focus();
  await reach(jose, use, 'the button to use the one that is there');
  await jose.keyboard.press('Enter');
  await jose.waitForURL(`**/documents/${lease}`); await settle(jose);
  await jose.getByText('This is the same file. Yours left the Inbox.').first().waitFor();
  await shot(jose, 'the-one-there');
  await jose.goto(`${base}/inbox`); await jose.waitForLoadState('networkidle');
  check(await items(jose).getByText('scan 0412.pdf').count() === 0, 'the item left the Inbox');

  // 3. He files another copy all the same; the Folder's managers read it.
  await send(jose, 'lease again.pdf', 'the lease');
  await notice(jose).waitFor();
  await fileIt(jose, 'lease again.pdf', 'Lease, for the bank', 'Finance');
  check(sql(`SELECT count(DISTINCT o.storage_key) FROM versions v JOIN original_files o ON o.version_id = v.id
             JOIN documents d ON d.id = v.document_id WHERE d.status = 'filed' AND d.title LIKE 'Lease%'`) === '1', 'the file is stored once');
  await admin.goto(`${base}/documents/${lease}`); await admin.waitForLoadState('networkidle');
  await admin.getByText('filed the same file again, in “Lease, for the bank”').waitFor();
  // The Inbox asks now and then what became of an upload: not while he leaves.
  await settle(jose); await jose.goto(`${base}/documents/${lease}`); await jose.waitForLoadState('networkidle');
  check(await jose.getByText('filed the same file again').count() === 0, 'only those who manage the Folder read that');

  // 4. A new Version that is the same file says which one it repeats.
  await admin.setInputFiles('[data-testid=version-input]', file('lease v2.pdf', 'the lease'));
  await admin.getByText('The same file as v1').waitFor({ timeout: 30000 });
  await shot(admin, 'same-as-v1'); await phone(admin, 'same-as-v1');

  // 5. Before a permanent delete the admin reads that a copy stays.
  sql(`UPDATE documents SET trashed_at = now(), trashed_by = created_by WHERE id = '${lease}'`);
  await admin.goto(`${base}/trash`); await admin.waitForLoadState('networkidle');
  await admin.getByRole('button', { name: /^Delete permanently/ }).click();
  const dialog = admin.getByRole('dialog');
  await dialog.getByText('The same file is also in “Lease, for the bank” and an Inbox item. It stays there.').waitFor();
  await admin.waitForTimeout(400);
  await shot(admin, 'a-copy-stays'); await phone(admin, 'a-copy-stays');

  await b.close();
})().catch((e) => { console.error(e); process.exit(1); });
