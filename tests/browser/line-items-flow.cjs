const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of what is found on the pages of a file (W14.5, D-218). An
// invoice is sent to the Inbox; the number in its QR code comes into the open
// filing form by itself and says where it is from. On the page of the filed
// Document its line items are a proposal, with the line that does not
// multiply marked; they are refused, shown again, confirmed and downloaded.
// Without a reference the Document offers the one in the code, and taking it
// changes nothing else. A Viewer sees the lines only once they are confirmed.
// axe finds no serious issue, on a desktop and a phone. What the worker finds
// is put there by hand: tests/findings.rs has the reader find it.
// Needs the web server and the scan worker on a fresh database with the demo
// seed, as scripts/browser-flows.sh makes them.
// Usage: node tests/browser/line-items-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-lines-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';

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
  await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
}

const lines = {
  page: 1,
  columns: ['Qty', 'Unit', 'Description', 'Unit Price', 'Amount'],
  amounts: 4,
  rows: [
    ['10', 'bags', 'Portland cement, 40 kg', '245.00', '2,450.00'],
    ['25', 'pcs', 'Deformed steel bar 12 mm x 6 m, grade 40, with mill certificate and delivery to site', '312.50', '7,812.50'],
    ['4', 'cu.m', 'Washed sand', '1,150.00', '4,500.00'],
  ],
  off: [2], total: ['Total Sales (VAT Inclusive)', '14,862.50'], adds_up: false, more: false,
};

(async () => {
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Vera Cruz', 'vera@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Viewer'
       WHERE u.email = 'vera@acme.test' ON CONFLICT DO NOTHING`);

  const b = await launch();
  console.log('screenshots in', dir);
  const open = async (width = 1440, height = 900) => (await b.newContext({ viewport: { width, height }, deviceScaleFactor: scale, acceptDownloads: true })).newPage();
  const p = await open();
  const shot = (page, name) => pictured(page, `${dir}/${name}.png`);
  await signIn(p, 'demo@acme.test');

  // 1. The number comes into the form, which is open already.
  await p.setInputFiles('[data-testid=upload-input]', path.join(__dirname, '../files/findings/invoice.pdf'));
  await p.locator('li', { hasText: 'invoice.pdf' }).getByText('Ready').waitFor({ timeout: 30000 });
  const reference = p.getByLabel('Reference no.');
  await reference.waitFor();
  const version = sql(`SELECT version_id FROM original_files WHERE company_id = '${company}' AND filename = 'invoice.pdf'`);
  sql(`INSERT INTO version_findings (company_id, version_id, text_of, reference, reference_page, reference_square, lines, lines_state)
       VALUES ('${company}', '${version}', now(), 'SI-2026-0042', 1, true, '${JSON.stringify(lines)}', 'proposed')
       ON CONFLICT (company_id, version_id) DO UPDATE SET lines = excluded.lines`);
  await p.getByText('From the QR code on page 1. Check it.').waitFor({ timeout: 15000 });
  check(await reference.inputValue() === 'SI-2026-0042', 'the number in the QR code comes into the open form');
  await shot(p, '1-filing');
  await reference.fill('SI-42');
  check(await p.getByText('From the QR code').count() === 0, 'what someone types is theirs');
  await p.waitForTimeout(2500);
  check(await reference.inputValue() === 'SI-42', 'and stays');
  await reference.fill('SI-2026-0042');
  await p.fill('#document_type', 'Invoice (purchase)');
  await p.fill('#document_date', '2026-12-05');
  await p.getByLabel('Supplier TIN').fill('123-456-789-000');
  await p.click('#folder'); await p.getByRole('option', { name: 'General', exact: true }).click();
  await p.click('button:has-text("File document")');
  await p.waitForFunction(() => !document.querySelector('form[aria-label^="File "]'));
  const id = sql(`SELECT document_id FROM versions WHERE id = '${version}'`);
  const held = () => sql(`SELECT concat_ws('|', coalesce(reference, 'none'), document_date, type_details) FROM documents WHERE id = '${id}'`);
  check(held().startsWith('SI-2026-0042|2026-12-05|'), 'it is filed with the number');

  // 2. The lines are a proposal.
  await p.goto(`${base}/documents/${id}`);
  const section = p.getByRole('region', { name: 'Line items', exact: true });
  await section.getByText('Not checked').waitFor();
  await section.getByText('The amounts don’t add up to Total Sales (VAT Inclusive), 14,862.50.').waitFor();
  await section.getByText('Check line 3: its quantity times its price is not its amount.').waitFor();
  check(await section.getByRole('link', { name: 'Download as CSV' }).count() === 0, 'nothing to download before someone confirms them');
  await shot(p, '2-proposed');
  const vera = await open();
  await signIn(vera, 'vera@acme.test');
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRA01', d.folder_id, r.id, 'view' FROM documents d, roles r
       WHERE d.id = '${id}' AND r.company_id = '${company}' AND r.name = 'Viewer' ON CONFLICT DO NOTHING`);
  await vera.goto(`${base}/documents/${id}`);
  await vera.getByRole('heading', { level: 1 }).waitFor();
  check(await vera.getByText('Line items').count() === 0, 'a Viewer is shown nothing that is only proposed');

  await section.getByRole('button', { name: 'Refuse lines' }).click();
  await section.getByText(/^Found on page 1 of v1\. Refused by /).waitFor();
  check(await section.getByRole('table').count() === 0, 'refused ones are out of the way');
  await shot(p, '3-refused');
  await section.getByRole('button', { name: 'Show them again' }).click();
  await section.getByRole('button', { name: 'Confirm lines' }).focus();
  await p.keyboard.press('Enter');
  await section.getByText(/^Found on page 1 of v1\. Confirmed by /).waitFor();
  await shot(p, '4-confirmed');
  const [file] = await Promise.all([p.waitForEvent('download'), section.getByRole('link', { name: 'Download as CSV' }).click()]);
  check(file.suggestedFilename() === 'invoice (line items).csv', `its name: ${file.suggestedFilename()}`);
  check(fs.readFileSync(await file.path(), 'utf8').includes('"4","cu.m","Washed sand","1,150.00","4,500.00"'), 'the lines are in it');
  await p.reload();
  await p.getByText('downloaded the line items of v1').first().waitFor();
  await p.getByText('confirmed the line items found in v1').first().waitFor();
  check(true, 'the Activity log says so');
  await vera.reload();
  const theirs = vera.getByRole('region', { name: 'Line items', exact: true });
  await theirs.getByText('Washed sand').waitFor();
  check(await theirs.getByRole('button').count() === 0, 'a Viewer reads the confirmed ones and answers for none');

  // 3. A Document without a reference is offered the one in the code.
  sql(`UPDATE documents SET reference = NULL WHERE id = '${id}'`);
  const before = held();
  await p.reload();
  await p.getByText('No reference is recorded. The QR code on page 1 says').waitFor();
  await shot(p, '5-offered');
  await p.setViewportSize({ width: 390, height: 844 });
  await noScroll(p, 'the Document page on a phone');
  await shot(p, '6-phone');
  await p.getByRole('button', { name: 'Use as reference' }).click();
  await p.getByText('No reference is recorded.').waitFor({ state: 'hidden' });
  check(held() === before.replace('none', 'SI-2026-0042'), 'the reference is recorded, and nothing else changed');
  await b.close();
})().catch((error) => { console.error(error); process.exit(1); });
