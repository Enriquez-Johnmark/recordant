const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// End-to-end check of D-122 criteria 1-4 in a real browser, against a running
// web server, a separate queue worker and an S3-compatible server.
// Usage: node tests/browser/inbox-flow.cjs <screenshot-dir>   (see spike README)
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-shots-'));
const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-files-'));
const scale = Number(process.env.SCALE || 1);
fs.writeFileSync(path.join(files, 'Meralco_Mar2026.pdf'), Buffer.concat([Buffer.from('%PDF-1.7\n'), Buffer.alloc(12 * 1024 * 1024, 'x')]));
fs.writeFileSync(path.join(files, 'ABC_Invoice_1043.pdf'), Buffer.concat([Buffer.from('%PDF-1.4\n'), Buffer.alloc(300000, 'y')]));
fs.writeFileSync(path.join(files, 'payment_details.pdf'), Buffer.concat([Buffer.from([0x4d, 0x5a, 0x90, 0x00, 0x03]), Buffer.alloc(5000)]));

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

(async () => {
  const b = await launch({ expected: /Failed to load resource|recordant-quarantine/ });
  console.log('screenshots in', dir);
  const p = await b.newPage({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: scale });
  const shot = name => pictured(p, `${dir}/${name}.png`, { fullPage: false });

  // Sign in: password, then enrol the authenticator (first sign-in).
  await p.goto('http://127.0.0.1:8000/login');
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', 'correct horse battery');
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  // A passkey is offered first (W1.6); this check uses the app.
  await withTheApp(p);
  const secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  // First sign-in: save the recovery codes (W1.6).
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
  await shot('inbox-empty');

  // Resumable upload: storage takes no part 3 until the page was opened again.
  let blocked = true;
  await p.route(/recordant-quarantine.*partNumber=3/, async route => (blocked ? route.abort('connectionreset') : route.continue()));
  const big = path.join(files, 'Meralco_Mar2026.pdf');
  await p.setInputFiles('[data-testid=upload-input]', big);
  await p.getByText(/Waiting for the connection/).waitFor({ timeout: 30000 });
  await shot('upload-waiting');
  const partsBefore = await p.evaluate(async () => {
    const id = Object.entries(localStorage).find(([k]) => k.startsWith('recordant-upload:'))[1];
    const r = await fetch(`/uploads/${id}`, { headers: { Accept: 'application/json' } }); return r.json();
  });
  console.log('after drop, storage holds parts', JSON.stringify(partsBefore.uploaded), 'of', partsBefore.part_count);

  // The browser asks before it closes a page that is sending (W3.2).
  const asked = [];
  p.on('dialog', async dialog => { asked.push(dialog.type()); await dialog.accept(); });
  await p.reload(); await p.waitForLoadState('networkidle');
  if (asked.join() !== 'beforeunload') throw new Error(`failed: leaving an upload asked ${JSON.stringify(asked)}`);
  blocked = false;

  // Choose the same file again: only the missing part is sent.
  const puts = [];
  p.on('request', r => r.method() === 'PUT' && r.url().includes('recordant-quarantine') && puts.push(new URL(r.url()).searchParams.get('partNumber')));
  await p.setInputFiles('[data-testid=upload-input]', big);
  await p.locator('li', { hasText: 'Meralco_Mar2026.pdf' }).getByText(/Security check|Ready/).waitFor({ timeout: 30000 });
  if (JSON.stringify(partsBefore.uploaded) !== '[1,2]' || JSON.stringify(puts) !== '["3"]') throw new Error(`failed: parts sent on resume: ${JSON.stringify(puts)}`);
  console.log('ok: after the page was closed, only the missing part was sent');

  // Two more files at once: a normal PDF and a program named .pdf.
  await p.setInputFiles('[data-testid=upload-input]', [path.join(files, 'ABC_Invoice_1043.pdf'), path.join(files, 'payment_details.pdf')]);
  await p.locator('li', { hasText: 'payment_details.pdf' }).getByText('Rejected').waitFor({ timeout: 30000 });
  await p.locator('li', { hasText: 'ABC_Invoice_1043.pdf' }).getByText('Ready').waitFor({ timeout: 30000 });
  await p.locator('li', { hasText: 'Meralco_Mar2026.pdf' }).getByText('Ready').waitFor({ timeout: 30000 });
  // A digitally signed PDF says so, and never that it is valid (W2.11, D-159).
  await p.setInputFiles('[data-testid=upload-input]', path.join(__dirname, '../files/signed.pdf'));
  const signedRow = p.locator('li', { hasText: 'signed.pdf' });
  await signedRow.getByText('Ready').waitFor({ timeout: 30000 });
  await signedRow.getByText('Digital signature intact').waitFor();
  if (await p.getByText(/digital signature/i).count() !== 1) throw new Error('another file is said to be signed');
  await signedRow.getByRole('link').click();
  await p.locator('form[aria-label="File signed.pdf"]').getByText('Digital signature intact').waitFor();
  await shot('signed-pdf');
  await p.setViewportSize({ width: 390, height: 844 }); await shot('signed-pdf-phone');
  await p.setViewportSize({ width: 1360, height: 860 });
  // One changed after it was signed says that (W14.9, D-227).
  const tampered = fs.readFileSync(path.join(__dirname, '../files/signed.pdf'));
  tampered[tampered.indexOf('opensource')] ^= 1;
  fs.writeFileSync(path.join(files, 'altered.pdf'), tampered);
  await p.setInputFiles('[data-testid=upload-input]', path.join(files, 'altered.pdf'));
  const alteredRow = p.locator('li', { hasText: 'altered.pdf' });
  await alteredRow.getByText('Ready').waitFor({ timeout: 30000 });
  await alteredRow.getByText('Digital signature not intact').waitFor();
  await alteredRow.getByRole('link').click();
  await p.locator('form[aria-label="File altered.pdf"]').getByText('The file was changed after it was signed').waitFor();
  await shot('altered-pdf');
  await p.setViewportSize({ width: 390, height: 844 }); await shot('altered-pdf-phone');
  await p.setViewportSize({ width: 1360, height: 860 });
  // Confidential papers are suggested the Folder General (W2.6, D-157).
  await p.goto('http://127.0.0.1:8000/document-types'); await p.waitForLoadState('networkidle');
  await p.click('#suggested-confidential'); await p.getByRole('option', { name: 'General' }).click();
  await p.getByText('Suggested Folder saved.').waitFor();
  await p.goto('http://127.0.0.1:8000/inbox'); await p.waitForLoadState('networkidle');
  await shot('inbox-ready');

  // File the selected item; the next ready item is selected afterwards (D-112).
  const first = await p.locator('form[aria-label^="File "] h2').textContent();
  // The type is typed or picked from the list; its fields follow (W2.3, D-153).
  await p.fill('#document_type', 'Invoice (purchase)');
  await p.getByLabel('Supplier TIN').fill('123-456-789-000');
  await p.getByLabel('VAT', { exact: true }).fill('1,234.50');
  await p.fill('#reference', 'MER-2026-03'); await p.fill('#document_date', '2026-03-15');
  // The other standard details, on every type (W2.5, D-156).
  await p.fill('#amount', '14,112.50'); await p.fill('#expiry_date', '2027-03-15'); await p.fill('#event_date', '2026-04-01');
  // The type's label and the Folder it suggests are filled in already.
  console.log('put in by the type:', await p.locator('#sensitivity').textContent(), '·', await p.locator('#folder').textContent(), '·', await p.locator('#folder-hint').textContent());
  await p.fill('#revision_label', 'Rev 2');
  if (await p.locator('#paper_location').count() !== 0) throw new Error('a place is asked for before the paper is said to be kept');
  await p.getByRole('radio', { name: 'We keep it' }).click();
  await p.fill('#paper_location', 'Cabinet B, drawer 2'); await p.fill('#paper_keeper', 'Accounting');
  await p.waitForTimeout(400); await shot('filing-panel');
  await p.click('button:has-text("File document")');
  await p.waitForFunction(f => !document.querySelector('form[aria-label^="File "] h2') || document.querySelector('form[aria-label^="File "] h2').textContent !== f, first);
  await p.waitForLoadState('networkidle');
  const next = await p.locator('form[aria-label^="File "] h2').textContent().catch(() => null);
  console.log('filed:', first, '→ next selected:', next, '· next title field:', await p.inputValue('#title'));
  await shot('after-filing');

  // Folder required: an empty folder is refused with a message.
  // An alias finds its type, and the field then shows the type's name.
  await p.fill('#document_type', 'or'); await p.locator('#document_type').blur();
  console.log('alias "or" chose:', await p.inputValue('#document_type'));
  // Without a label nothing is suggested, so the Folder is still to choose.
  await p.click('#sensitivity'); await p.getByRole('option', { name: 'No label' }).click();
  await p.click('button:has-text("File document")');
  await p.locator('[role=alert]').first().waitFor();
  console.log('validation message:', await p.locator('[role=alert]').first().textContent());

  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
