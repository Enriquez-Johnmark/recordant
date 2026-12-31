const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// End-to-end check of D-122 criteria 1-4 in a real browser, against a running
// web server, a separate queue worker and an S3-compatible server.
// Usage: node tests/browser/inbox-flow.cjs <screenshot-dir>   (see spike README)
const fs = require('fs');
const os = require('os');
const path = require('path');
const { execFileSync } = require('child_process');
const { noScroll, pictured, reach } = require('./support/accessible.cjs');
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

const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
function sql(query) { return execFileSync('psql', [db, '-At', '-c', query]).toString().trim(); }
function check(ok, what) { if (!ok) throw new Error(`failed: ${what}`); console.log(`ok: ${what}`); }

/** As the worker does when it has made the one page of the item `name`: its containers are not here (tests/pictures.rs). */
function drawn(name, picture) {
  const [company, version, folder] = sql(`SELECT v.company_id, v.id, c.storage_folder FROM documents d JOIN versions v ON v.document_id = d.id JOIN companies c ON c.id = d.company_id WHERE d.title = '${name}'`).split('|');
  const key = `${folder}/page-of-${version}`;
  execFileSync('python3', ['-c', `
import boto3, sys
boto3.client("s3", endpoint_url="http://127.0.0.1:9000", region_name="us-east-1", aws_access_key_id="dev-worker-derived", aws_secret_access_key="dev-worker-derived").put_object(
    Bucket="recordant-derived", Key=sys.argv[1], Body=sys.stdin.buffer.read())`, key], { input: picture });
  sql(`INSERT INTO derived_files (company_id, id, version_id, kind, page, storage_key, sha256, size_bytes, media_type)
       VALUES ('${company}', new_ulid(), '${version}', 'preview', 1, '${key}', repeat('a', 64), ${picture.length}, 'image/jpeg')`);
  sql(`INSERT INTO previews (company_id, version_id, pages, ready) VALUES ('${company}', '${version}', 1, 1)`);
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
  // The one that was not accepted is put away once its sender has seen why.
  await p.getByRole('button', { name: 'Put away: payment_details.pdf' }).click();
  await p.locator('li', { hasText: 'payment_details.pdf' }).waitFor({ state: 'detached' });
  console.log('ok: a file that was not accepted is put away');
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

  // W3.7: the file beside its form, as soon as it is drawn; one nobody needs is taken out, and back.
  const paper = await (await b.newContext({ viewport: { width: 1000, height: 1414 } })).newPage();
  await paper.setContent('<body style="font: 22px serif; margin: 100px"><h1>ABC Trading, invoice 1043</h1><p>12 boxes of bond paper, 14,112.50 pesos, due 15 April 2026.</p>');
  const picture = await paper.screenshot({ type: 'jpeg', quality: 80 });
  await paper.context().close();
  const menu = p.getByRole('navigation').getByRole('link', { name: /^Inbox/ }).first();
  const count = async () => Number((await menu.textContent()).match(/\d+/)?.[0] ?? 0);
  const invoice = p.locator('ul[aria-label="Inbox items"] li', { hasText: 'ABC_Invoice_1043.pdf' });
  await p.goto('http://127.0.0.1:8000/inbox'); await p.waitForLoadState('networkidle');
  if (await invoice.count() === 0) throw new Error('the invoice was filed already');
  await p.setViewportSize({ width: 1440, height: 900 });
  await invoice.getByRole('link').click();
  await p.getByText('The preview is being made. It is usually here within a minute.').waitFor();
  drawn('ABC_Invoice_1043.pdf', picture);
  const shown = p.getByAltText('Page 1 of ABC_Invoice_1043.pdf');
  await shown.waitFor({ timeout: 60000 });
  check(await shown.evaluate(image => image.complete && image.naturalWidth > 500), 'the file is shown beside its form');
  const before = await count();
  check(before > 0, `the menu says how many are to file: ${before}`);
  await shot('inbox-preview');
  await p.setViewportSize({ width: 1100, height: 800 });
  // The page draws itself again a moment after the window has changed.
  check(await shown.waitFor({ state: 'detached', timeout: 5000 }).then(() => true, () => false), 'with less room it is asked for');
  await p.getByRole('button', { name: 'Show the file' }).click(); await shown.waitFor();
  await p.waitForTimeout(300); await shot('inbox-preview-narrow');
  await p.setViewportSize({ width: 1440, height: 900 });

  await reach(p, p.getByRole('button', { name: 'Not needed' }), 'Not needed'); await p.keyboard.press('Enter');
  const out = p.getByRole('button', { name: 'Take it out' });
  check(await out.evaluate(button => button === document.activeElement), 'the keyboard goes with the question');
  await shot('inbox-not-needed');
  await p.getByRole('button', { name: 'Keep it' }).click();
  check(await p.getByRole('button', { name: 'Not needed' }).evaluate(button => button === document.activeElement), 'and back');
  await p.getByRole('button', { name: 'Not needed' }).click(); await out.click();
  await p.getByText('Taken out of the Inbox.').waitFor(); await invoice.waitFor({ state: 'detached' });
  check(await count() === before - 1, 'the menu counts one less');
  await p.getByText('Taken out (1)').click();
  await p.getByText(/^Not needed · .* · deleted on /).waitFor(); await shot('inbox-taken-out');
  await p.getByRole('button', { name: 'Put back: ABC_Invoice_1043.pdf' }).click();
  await p.getByText('Back in the Inbox.').waitFor(); await invoice.waitFor();
  check(await count() === before, 'and one more when it is back');

  // On a phone the list and an item are each a page of their own.
  await p.setViewportSize({ width: 390, height: 844 });
  await p.goto('http://127.0.0.1:8000/inbox'); await p.waitForLoadState('networkidle');
  check(!(await p.locator('form[aria-label^="File "]').isVisible()), 'a phone starts with the list');
  await noScroll(p, 'the list on a phone'); await shot('inbox-phone');
  await invoice.getByRole('link').click();
  await p.locator('form[aria-label="File ABC_Invoice_1043.pdf"]').waitFor();
  check(!(await invoice.isVisible()), 'and an item takes its place');
  await noScroll(p, 'an item on a phone'); await shot('inbox-item-phone');
  await p.getByRole('button', { name: 'Show the file' }).click(); await shown.waitFor(); await p.waitForTimeout(300);
  await noScroll(p, 'the file on a phone'); await shot('inbox-file-phone');
  await p.locator('main, body').first().getByRole('link', { name: 'Inbox', exact: true }).last().click();
  await invoice.waitFor(); check(true, 'with a way back to the list');

  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
