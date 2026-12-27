const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of files that do not pass their checks (W3.3, D-193). The
// demo admin sends one with a virus, which is refused and says why, and two
// that cannot be checked completely, which wait under "Held files". They
// refuse one, and accept the other after their password: it becomes a
// Document that says "Not fully checked" wherever its file is given. A new
// Version is held in the same way. Our staff lets the first one through. A
// check that takes long says so. axe finds no serious issue.
// The scanner is scripts/scanner-stand-in.py. Needs the web server and the
// scan worker on a fresh database with the demo seed.
// Usage: node tests/browser/held-files-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-held-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-held-'));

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
  fs.writeFileSync(path.join(files, name), content);
  return path.join(files, name);
}
// Both in pieces, or this file would be what they are.
const virus = ['X5O!P%@AP[4\\PZX54(P^)7CC)7}$', 'EICAR-STANDARD-', 'ANTIVIRUS-TEST-FILE!$H+H*'].join('');
const deep = (what) => `%PDF-1.7\n${what} PACKED-TOO-${'DEEPLY'}\n`;

(async () => {
  const b = await launch();
  console.log('screenshots in', dir);
  const p = await b.newPage({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: scale });
  const shot = (name) => pictured(p, `${dir}/${name}.png`, { fullPage: false });
  const phone = async (name) => {
    await p.setViewportSize({ width: 390, height: 844 });
    await noScroll(p, name); await shot(`${name}-phone`);
    await p.setViewportSize({ width: 1360, height: 860 });
  };

  await p.goto(`${base}/login`);
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', password);
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');

  await p.setInputFiles('[data-testid=upload-input]', [
    file('Invoice 1043.txt', virus), file('Site plans.pdf', deep('plans')), file('Old payroll.pdf', deep('payroll')),
  ]);
  const held = p.getByRole('region', { name: 'Held files' });
  const items = p.getByRole('list', { name: 'Inbox items' });
  const infected = items.locator('li', { hasText: 'Invoice 1043.txt' });
  await infected.getByText('A virus was found in this file').waitFor({ timeout: 30000 });
  await held.getByText('Site plans.pdf').waitFor({ timeout: 30000 });
  await held.getByText('Old payroll.pdf').waitFor({ timeout: 30000 });
  check(await items.getByText('Site plans.pdf').count() === 0, 'a held file is shown once, where an admin decides');
  check(Number(sql("SELECT count(*) FROM documents")) === 0, 'none of them became a Document');
  await shot('held-files'); await phone('held-files');

  await held.getByRole('button', { name: 'Refuse, Old payroll.pdf' }).click();
  await items.locator('li', { hasText: 'Old payroll.pdf' }).getByText('An admin decided not to keep this file').waitFor();
  check(await held.getByText('Old payroll.pdf').count() === 0, 'a refused one is gone from there, and its sender reads why');

  // Accepting asks for the password, ten minutes after the last time.
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await held.getByRole('button', { name: 'Accept the risk, Site plans.pdf' }).click();
  await p.getByRole('heading', { name: 'Enter your password to continue' }).waitFor(); await p.waitForTimeout(400);
  check(sql("SELECT status FROM uploads WHERE filename = 'Site plans.pdf'") === 'held', 'nothing happens before the password is given');
  await p.fill('#reentry-password', password);
  await shot('accept-password');
  await p.getByRole('button', { name: 'Continue' }).click();
  const plans = items.locator('li', { hasText: 'Site plans.pdf' });
  await plans.getByText('Ready').waitFor({ timeout: 30000 });
  await plans.getByText('Not fully checked').waitFor();
  check(await held.count() === 0, 'nothing is left to decide, so the list is gone');
  await plans.getByRole('link').click();
  await p.locator('form[aria-label="File Site plans.pdf"]').getByText('Not fully checked').waitFor();
  check(await p.locator('form').getByText('Checked', { exact: true }).count() === 0, 'and never says that it is checked');
  await shot('accepted'); await phone('accepted');

  // Filed, its Document says so where the file is given.
  await p.fill('#document_type', 'Invoice (purchase)');
  await p.click('#folder'); await p.getByRole('option', { name: 'General' }).click();
  await p.click('button:has-text("File document")');
  await p.waitForFunction(() => !document.querySelector('form[aria-label="File Site plans.pdf"]'));
  const id = sql("SELECT id FROM documents WHERE status = 'filed'");
  check(id !== '', 'an accepted file is filed like any other');
  await p.goto(`${base}/documents/${id}`); await p.waitForLoadState('networkidle');
  await p.getByText('It could not be checked for viruses completely. An admin accepted that.').first().waitFor();
  await shot('document'); await phone('document');

  // A new Version is held in the same way, and decided about in the Inbox.
  await p.setInputFiles('[data-testid=version-input]', file('Site plans B.pdf', deep('plans B')));
  await p.getByText('Held. This file is too large or packed too deeply').waitFor({ timeout: 30000 });
  await shot('new-version-held');
  await p.goto(`${base}/inbox`); await p.waitForLoadState('networkidle');
  await held.getByRole('button', { name: 'Accept the risk, Site plans B.pdf' }).click();
  await held.waitFor({ state: 'detached', timeout: 30000 });
  for (let i = 0; i < 60 && sql(`SELECT count(*) FROM versions WHERE document_id = '${id}'`) !== '2'; i += 1) await p.waitForTimeout(500);
  check(sql(`SELECT count(*) FROM versions WHERE document_id = '${id}'`) === '2', 'the password is asked once in 10 minutes, and the Version is added');

  // Our staff looked at the first file, and the scanner is wrong.
  const [company, upload] = sql("SELECT company_id, id FROM uploads WHERE filename = 'Invoice 1043.txt'").split('|');
  execFileSync('./target/debug/recordant', ['upload:release', company, upload, '--reason', 'The test file of all scanners']);
  await p.reload();
  await infected.getByText('Ready').waitFor({ timeout: 30000 });
  check(true, 'a file our staff lets through is checked again and arrives');

  // A check that takes long.
  sql("UPDATE uploads SET status = 'quarantined', reject_reason = NULL, updated_at = now() - interval '20 minutes' WHERE filename = 'Old payroll.pdf'");
  await p.reload();
  await items.locator('li', { hasText: 'Old payroll.pdf' }).getByText('takes longer than usual').waitFor();
  await shot('slow');

  await p.goto(`${base}/activity`); await p.waitForLoadState('networkidle');
  for (const said of ['which had a virus (Eicar-Test-Signature) and was refused', 'accepted Site plans.pdf, though it couldn’t be checked completely', 'let Invoice 1043.txt through, which the scanner took for a virus']) {
    await p.getByText(new RegExp(said.replace(/[()]/g, '\\$&').replace('’', "['’]"))).first().waitFor();
  }
  check(true, 'the Activity page tells of each');
  await shot('activity');
  await b.close();
})().catch((error) => { console.error(error); process.exit(1); });
