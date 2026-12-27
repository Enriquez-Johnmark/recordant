const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of importing many files at once (W15.4, D-220). The demo admin
// chooses a folder on the computer, reads everything that is wrong with their
// CSV file before anything is sent, puts it right, sees what will happen and
// sends it all; the page follows until each file is filed where the folder
// says, and the report names every one. A second import is of a ZIP file, and
// its tab is closed halfway: choosing the same ZIP file again sends only what
// is missing. Another person sees none of it. axe finds no serious issue.
// Needs the web server and the scan worker on a fresh database with the demo
// seed. Usage: node tests/browser/import-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-import-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-to-import-'));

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

/** A small PDF, by its first bytes, at `name` inside `root`. */
function put(root, name, more = '') {
  const file = path.join(root, name);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, `%PDF-1.7\n${name} ${more}\n`);
}

(async () => {
  const company = sql(`SELECT company_id FROM memberships m JOIN users u ON u.id = m.user_id WHERE u.email = 'demo@acme.test'`);
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Jose Reyes', 'jose@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Admin' WHERE u.email = 'jose@acme.test'`);

  const b = await launch({ expected: /Failed to load resource|recordant-quarantine|Load failed|access control/ });
  console.log('screenshots in', dir);
  const page = async () => (await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale, acceptDownloads: true })).newPage();
  const phone = async (p, name) => {
    await p.setViewportSize({ width: 390, height: 844 });
    await noScroll(p, name); await pictured(p, `${dir}/${name}-phone.png`);
    await p.setViewportSize({ width: 1440, height: 900 });
  };
  const both = async (p, name) => { await pictured(p, `${dir}/${name}.png`); await phone(p, name); };
  const saved = async (p, press) => {
    const [download] = await Promise.all([p.waitForEvent('download'), press()]);
    return fs.readFileSync(await download.path(), 'utf8');
  };
  const p = await page();
  await signIn(p, 'demo@acme.test');

  // The office's old folder: two years, a file nobody can open, an empty one,
  // and what a computer keeps for itself.
  const office = path.join(files, 'Old office');
  put(office, 'Rules.pdf');
  put(office, '2024/Invoice 1.pdf'); put(office, '2024/Invoice 2.pdf');
  put(office, '2025/Rent/Receipt.pdf');
  fs.writeFileSync(path.join(office, '2025', 'Setup.exe'), 'MZ, a program');
  fs.writeFileSync(path.join(office, '2025', 'Empty.pdf'), '');
  fs.writeFileSync(path.join(office, '2024', 'Thumbs.db'), 'thumbs');

  // 1. From the Folders page to a form that waits for its three answers.
  await p.goto(`${base}/folders`); await p.waitForLoadState('networkidle');
  await p.getByRole('link', { name: 'Import files' }).click();
  await p.waitForURL('**/imports/new**');
  const checkIt = p.getByRole('button', { name: 'Check what will happen' });
  check(await checkIt.isDisabled(), 'nothing can be checked before something is chosen');
  await both(p, 'nothing-chosen');
  await p.setInputFiles('[data-testid=import-folder]', office);
  await p.getByText('6 files in Old office. 1 file that a computer keeps for itself is left out.').waitFor();
  await p.click('#folder'); await p.getByRole('option', { name: 'General', exact: true }).click();
  await p.fill('#type', 'Invoice (purchase)'); await p.keyboard.press('Tab');

  // 2. The list of files is a CSV file to fill in. Two things are wrong with
  // what comes back, and both are said, each with its row.
  const list = await saved(p, () => p.getByRole('button', { name: 'Download the list of files' }).click());
  check(list.includes('2024/Invoice 1.pdf') && !list.includes('Thumbs.db'), 'the list has each file');
  const csv = (rows) => ({ name: 'details.csv', mimeType: 'text/csv', buffer: Buffer.from(`\uFEFFFile,Title,Document date,Amount\r\n${rows}`) });
  await p.setInputFiles('[data-testid=import-details]', csv('2024/Invoice 1.pdf,January rice,31/01/2024,1000\r\n2024/Invoice 9.pdf,Nowhere,,\r\n'));
  await p.getByText('details.csv').waitFor();
  await checkIt.click();
  await p.getByText('2 things have to be put right first. Nothing was sent.').waitFor();
  check(await p.getByText(/^Row 2, /).count() === 1 && await p.getByText(/^Row 3, /).count() === 1, 'each problem says its row');
  await both(p, 'problems');
  check(sql('SELECT count(*) FROM imports') === '0', 'nothing was kept');

  // 3. With the row gone and the day first, it says what will happen.
  await p.setInputFiles('[data-testid=import-details]', csv('2024/Invoice 1.pdf,January rice,31/01/2024,1000\r\n'));
  await p.getByLabel(/^Dates such as/).check();
  await checkIt.click();
  await p.getByText('5 files will be sent').waitFor();
  await p.getByText('3 Folders will be made.').waitFor();
  await p.getByText('4 files are not in your CSV file').waitFor();
  await p.getByText('1 file can’t be imported').waitFor();
  await both(p, 'what-will-happen');

  // 4. It is sent and followed to the end.
  await p.getByRole('button', { name: 'Import 5 files' }).click();
  await p.waitForURL(/\/imports\/[0-9A-Z]{26}$/);
  const first = p.url().split('/').pop();
  const count = (name) => p.locator('dl > div', { has: p.getByText(name, { exact: true }) }).locator('dd');
  await p.waitForFunction(() => /Filed/.test(document.querySelector('dl')?.textContent ?? '') && document.querySelector('dl dd')?.textContent === '4', null, { timeout: 60000 });
  check((await count('Need a look').textContent()) === '2', 'the empty file and the program need a look');
  await p.getByText('2025/Setup.exe').waitFor(); await p.getByText('2025/Empty.pdf').waitFor();
  await both(p, 'what-became-of-them');
  const where = sql(`SELECT string_agg(coalesce(up.name || '/', '') || f.name || '/' || d.title, '|' ORDER BY d.title) FROM documents d
                     JOIN folders f ON f.id = d.folder_id LEFT JOIN folders up ON up.id = f.parent_id WHERE d.status = 'filed'`);
  check(where === 'General/2024/Invoice 2|General/2024/January rice|2025/Rent/Receipt|General/Rules', `each is in its Folder: ${where}`);
  check(sql(`SELECT document_date || ' ' || amount FROM documents WHERE title = 'January rice'`) === '2024-01-31 1000.00', 'with what the list says of it');
  const report = await saved(p, () => p.getByRole('link', { name: 'Download the report' }).click());
  check(report.trim().split('\n').length === 7 && report.includes('2025/Setup.exe'), 'the report has every file');

  // 5. A ZIP file of 30, with a tab that is closed halfway.
  const zipped = path.join(files, 'zipped');
  for (let n = 1; n <= 30; n += 1) put(zipped, `Receipts/Receipt ${String(n).padStart(2, '0')}.pdf`, 'x'.repeat(2000));
  const zip = path.join(files, 'Receipts.zip');
  execFileSync('python3', ['-c', 'import shutil, sys; shutil.make_archive(sys.argv[1], "zip", sys.argv[2])', zip.replace(/\.zip$/, ''), zipped]);
  await p.goto(`${base}/imports/new`); await p.waitForLoadState('networkidle');
  await p.setInputFiles('[data-testid=import-zip]', zip);
  await p.getByText('30 files in Receipts').waitFor();
  await p.click('#folder'); await p.getByRole('option', { name: 'General', exact: true }).click();
  await p.fill('#type', 'Payment Receipt (OR / CR / AR)'); await p.keyboard.press('Tab');
  await checkIt.click();
  // From here storage takes only the first twelve.
  let taken = 0;
  await p.route(/recordant-quarantine/, (route) => { if (route.request().method() !== 'PUT') return route.continue(); taken += 1; return taken <= 12 ? route.continue() : undefined; });
  await p.getByRole('button', { name: 'Import 30 files' }).click();
  await p.waitForURL(/\/imports\/[0-9A-Z]{26}$/);
  const second = p.url().split('/').pop();
  const sent = () => Number(sql(`SELECT count(*) FROM import_files f JOIN uploads u ON u.id = f.upload_id WHERE f.import_id = '${second}' AND u.status <> 'uploading'`));
  for (let tries = 0; sent() < 12 && tries < 120; tries += 1) await p.waitForTimeout(250);
  check(sent() === 12, 'twelve arrived');
  // The panel says so on another page.
  await p.getByRole('link', { name: 'Imports' }).click(); await p.waitForURL('**/imports');
  await p.getByRole('region', { name: 'Import', exact: true }).getByText(/^Import: /).waitFor();
  await both(p, 'on-another-page');
  const context = p.context();
  await p.close({ runBeforeUnload: false });
  const again = await context.newPage();
  await again.goto(`${base}/imports/${second}`); await again.waitForLoadState('networkidle');
  await again.getByText('Choose the same folder or ZIP files again, and only what is missing is sent.').waitFor();
  await both(again, 'carry-on');
  let puts = 0;
  again.on('request', (request) => { if (request.method() === 'PUT') puts += 1; });
  await again.setInputFiles('[data-testid=import-zip]', zip);
  await again.waitForFunction(() => document.querySelector('dl dd')?.textContent === '30', null, { timeout: 90000 });
  // Fewer when storage has the bytes of some that the first tab did not finish.
  check(puts > 0 && puts <= 18, `only what was missing was sent: ${puts}`);
  check(sql(`SELECT count(DISTINCT d.id) FROM import_files i JOIN uploads u ON u.id = i.upload_id JOIN documents d ON d.id = u.document_id JOIN folders f ON f.id = d.folder_id
             WHERE i.import_id = '${second}' AND f.name = 'General' AND d.status = 'filed'`) === '30'
    && sql(`SELECT count(*) FROM documents WHERE title LIKE 'Receipt __'`) === '30', 'each is filed once');
  await again.goto(`${base}/imports`); await again.waitForLoadState('networkidle');
  check(await again.getByRole('main').getByRole('listitem').count() === 2, 'both are listed');
  await both(again, 'imports');

  // 6. Another admin sees neither.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  await jose.goto(`${base}/imports`); await jose.getByText('You haven’t imported anything yet.').waitFor();
  for (const id of [first, second]) check((await jose.goto(`${base}/imports/${id}`)).status() === 404, 'their import is not there for another');

  await b.close();
  console.log('all checks passed');
})().catch((e) => { console.error(e); process.exitCode = 1; }).finally(() => { fs.rmSync(files, { recursive: true, force: true }); process.exit(); });
