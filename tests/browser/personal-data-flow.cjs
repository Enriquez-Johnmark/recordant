const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of what a company holds about one person (W11.4, D-215): an
// admin adds a Contact, files say its name too, and the Personal data page
// finds them; the report is saved as a file; the Contact is deleted and
// erased; the entries of the log lose their details; and then nothing names
// the person. On a desktop and a phone.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes them.
// Usage: node tests/browser/personal-data-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-personal-data-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';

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
(async () => {
  const company = sql(`SELECT company_id FROM memberships m JOIN users u ON u.id = m.user_id WHERE u.email = 'demo@acme.test'`);
  const demo = sql(`SELECT id FROM users WHERE email = 'demo@acme.test'`);
  const id = (kind, n) => `01KC0000000000000000${kind}${String(n).padStart(4, '0')}`;
  sql(`INSERT INTO documents (company_id, id, title, status, folder_id, document_type_id, created_by, filed_by, filed_at)
       SELECT '${company}', x.id, x.title, 'filed', f.id, t.id, ${demo}, ${demo}, now()
       FROM (VALUES ('${id('DC', 1)}', 'Employment contract, Juan dela Cruz'), ('${id('DC', 2)}', 'Dela Cruz, Juan: leave form'),
                    ('${id('DC', 3)}', 'Lease of the Makati office')) x (id, title),
         (SELECT id FROM folders WHERE company_id = '${company}' ORDER BY id LIMIT 1) f,
         (SELECT id FROM document_types WHERE company_id = '${company}' ORDER BY id LIMIT 1) t`);

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  const context = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale, acceptDownloads: true });
  const p = await context.newPage();
  p.on('pageerror', e => errs.push(e.message));
  p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
  await p.goto(`${base}/login`);
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', password);
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox');
  const shot = (name) => pictured(p, `${dir}/${name}.png`);
  const find = async (names) => {
    await p.getByLabel('Name, email, phone or TIN').fill(names);
    await p.getByRole('button', { name: 'Find', exact: true }).click();
  };
  const oldPassword = () => sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  const again = async () => { await p.locator('#reentry-password').waitFor(); await p.fill('#reentry-password', password); };

  await p.goto(`${base}/contacts`);
  await p.getByRole('button', { name: 'New Contact' }).click();
  await p.fill('#contact-name', 'Juan dela Cruz');
  await p.getByRole('radio', { name: 'Person' }).check();
  await p.fill('#contact-email', 'juan@example.test');
  await p.getByRole('button', { name: 'Add Contact' }).click();
  await p.getByRole('heading', { name: 'Juan dela Cruz' }).waitFor();

  await p.goto(`${base}/company-settings`);
  await p.getByRole('link', { name: 'Personal data' }).click();
  await p.getByRole('heading', { name: 'Find a person' }).waitFor();
  await shot('1-empty');
  await find('a');
  await p.getByText('Each line needs at least 3 letters').waitFor();
  await shot('2-too-short');
  await find('Juan dela Cruz');
  const says = p.getByRole('heading', { name: 'Found 2 Documents, 1 Contact and 1 log entry.' });
  await says.waitFor();
  check(await says.evaluate((heading) => heading === globalThis.document.activeElement), 'what was found has the focus');
  check(new URL(p.url()).search === '', 'and what was typed is not in the address');
  await shot('3-found');

  oldPassword();
  await p.getByRole('button', { name: 'Download as CSV' }).click();
  await again();
  const [file] = await Promise.all([p.waitForEvent('download'), p.keyboard.press('Enter')]);
  const kept = path.join(dir, 'report.csv');
  await file.saveAs(kept);
  const report = fs.readFileSync(kept, 'utf8');
  fs.unlinkSync(kept);
  check(/^recordant-personal-data-.*\.csv$/.test(file.suggestedFilename()) && !file.suggestedFilename().includes('Juan'), `the file is called ${file.suggestedFilename()}`);
  check(report.trim().split('\n').length === 5 && !report.includes('Makati'), 'and has a line for each thing that was found');
  await p.getByText('Downloaded. The Activity log says that you did').waitFor();

  // The Contact goes: deleted, then erased for good.
  await p.getByRole('region', { name: 'Contacts' }).getByRole('link', { name: 'Juan dela Cruz' }).click();
  await p.getByRole('button', { name: 'Delete', exact: true }).click();
  await p.getByRole('button', { name: 'Delete Contact' }).click();
  await p.waitForURL((url) => url.pathname === '/contacts');
  await p.goto(`${base}/contacts/deleted`);
  await p.getByRole('button', { name: 'Erase' }).first().click();
  await p.getByRole('dialog').waitFor();
  await p.waitForFunction(() => globalThis.document.getAnimations().length === 0);
  await shot('4-erase-contact');
  oldPassword();
  await p.getByRole('dialog').getByRole('button', { name: 'Erase' }).click();
  await again();
  await p.keyboard.press('Enter');
  await p.getByText('erased').first().waitFor();
  await p.waitForFunction(() => !globalThis.document.body.innerText.includes('Juan dela Cruz'));
  await shot('5-erased');

  // A Document whose title said it once: only the log still does.
  await p.goto(`${base}/documents/${id('DC', 2)}`);
  await p.getByRole('button', { name: 'Edit details' }).click();
  await p.fill('#edit-title', 'Leave form 12');
  await p.getByRole('button', { name: 'Save details' }).click();
  await p.getByRole('heading', { name: 'Leave form 12' }).waitFor();
  await p.goto(`${base}/personal-data`);
  await find('Juan dela Cruz');
  await p.getByRole('heading', { name: 'Found 1 Document and 1 log entry.' }).waitFor();
  await p.getByLabel('Choose all').check();
  await p.getByRole('button', { name: 'Erase details of 1 entry' }).click();
  await p.getByRole('group', { name: 'Erase the details of 1 entry?' }).waitFor();
  await shot('6-erase-details');
  await p.setViewportSize({ width: 390, height: 844 });
  await noScroll(p, 'the Personal data page on a phone');
  await shot('7-phone');
  await p.setViewportSize({ width: 1440, height: 900 });
  await p.getByRole('button', { name: 'Erase details', exact: true }).click();
  await p.getByRole('heading', { name: 'Found 1 Document.' }).waitFor();
  check(sql(`SELECT count(*) FROM activity_payloads WHERE payload::text ILIKE '%juan%'`) === '0', 'no entry of the log names the person');
  await shot('8-gone');
  await p.goto(`${base}/activity`);
  await p.getByText('erased the details of 1 entry of this log').first().waitFor();
  await p.getByText('downloaded a report of what the company holds about a person').first().waitFor();
  check(true, 'and the log says what was done');

  check(errs.length === 0, `no error in the browser's console ${errs.join('; ')}`);
  await b.close();
})().catch((e) => { console.error(e); process.exit(1); });
