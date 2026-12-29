const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of share links (W12.1, D-248): Demo lets the managers of a
// Folder share, makes a link to a lease for a notary and sees it once; the
// notary opens it without an account, looks at its pages, and can take no file.
// A second link has a password and gives the file. Demo sees how often each
// was opened, ends one, and it opens nothing, like one that never was. What
// the picture jobs make is put there as they do it; tests/pictures.rs runs
// them.
// Needs the web server, the scan worker and the S3-compatible server on a
// fresh database with the demo seed, as scripts/browser-flows.sh makes it.
// Usage: node tests/browser/sharing-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-sharing-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const folder = '01KC00000000000000000FDS01';
const lease = '01KC0000000000000000DCS101';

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

/** A small PDF, which `words` make another than the last. */
function pdf(words) {
  const objects = ['<</Type/Catalog/Pages 2 0 R>>', '<</Type/Pages/Count 1/Kids[3 0 R]>>', '<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]>>', `(${words})`];
  let file = '%PDF-1.4\n'; const places = [];
  objects.forEach((object, n) => { places.push(file.length); file += `${n + 1} 0 obj\n${object}\nendobj\n`; });
  const list = file.length;
  file += `xref\n0 ${places.length + 1}\n0000000000 65535 f \n${places.map(place => `${String(place).padStart(10, '0')} 00000 n \n`).join('')}trailer<</Size ${places.length + 1}/Root 1 0 R>>\nstartxref\n${list}\n%%EOF\n`;
  return Buffer.from(file, 'latin1');
}

/** As the worker does when it has made the one page of Version 1. */
function made(content) {
  const version = sql(`SELECT id FROM versions WHERE document_id = '${lease}' AND number = 1`);
  const key = `${sql(`SELECT storage_folder FROM companies WHERE id = '${company}'`)}/shared-page-1`;
  execFileSync('python3', ['-c', `
import boto3, sys
boto3.client("s3", endpoint_url="http://127.0.0.1:9000", region_name="us-east-1", aws_access_key_id="dev-worker-derived", aws_secret_access_key="dev-worker-derived").put_object(
    Bucket="recordant-derived", Key=sys.argv[1], Body=sys.stdin.buffer.read())`, key], { input: content });
  sql(`INSERT INTO derived_files (company_id, id, version_id, kind, page, storage_key, sha256, size_bytes, media_type)
       VALUES ('${company}', new_ulid(), '${version}', 'preview', 1, '${key}', repeat('a', 64), ${content.length}, 'image/jpeg')`);
  sql(`INSERT INTO previews (company_id, version_id, pages, ready) VALUES ('${company}', '${version}', 1, 1)`);
}

/** The password is asked for again, as it is some minutes after signing in. */
function asksAgain() {
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0')`);
}

(async () => {
  sql(`INSERT INTO folders (company_id, id, parent_id, name, restricted) VALUES ('${company}', '${folder}', NULL, 'Leases', false)`);
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
       SELECT '${company}', '${lease}', 'Lease of Unit 3B', u.id, 'filed', '${folder}', now(), t.id
       FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract' WHERE u.email = 'demo@acme.test'`);
  const b = await launch();
  console.log('screenshots in', dir);
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);
  const wide = p => p.setViewportSize({ width: 1440, height: 900 });
  const phone = async (p, what, name) => {
    await p.setViewportSize({ width: 390, height: 844 }); await noScroll(p, `${what} on a phone`); await shot(p, name); await wide(p);
  };
  const page = async () => (await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale })).newPage();
  const open = async p => { await p.goto(`${base}/documents/${lease}`); await p.waitForLoadState('networkidle'); };
  const paper = await (await b.newContext({ viewport: { width: 1000, height: 1414 } })).newPage();
  await paper.setContent(`<body style="font: 20px serif; margin: 100px"><h1>Lease of Unit 3B</h1>${Array.from({ length: 20 }, (_, line) => `<p>${line + 1}. The lessee keeps the unit in good order and pays the rent on time.</p>`).join('')}`);
  const drawn = await paper.screenshot({ type: 'jpeg', quality: 80 });
  await paper.context().close();

  // 1. Nobody shares until an admin says who may.
  const demo = await page(); await signIn(demo, 'demo@acme.test');
  await open(demo);
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-files-')), 'lease.pdf');
  fs.writeFileSync(file, pdf('lease'));
  const chooser = demo.waitForEvent('filechooser');
  await demo.getByRole('button', { name: 'Upload new version' }).click();
  await (await chooser).setFiles(file);
  await demo.getByText('lease.pdf was added as a Draft.').waitFor({ timeout: 60000 });
  made(drawn);
  sql(`UPDATE version_states SET state = 'official' WHERE document_id = '${lease}'`);
  await open(demo);
  check(await demo.getByRole('heading', { name: 'Shared outside' }).count() === 0, 'at first nobody can share');
  await demo.goto(`${base}/company-settings`); await demo.waitForLoadState('networkidle');
  const settings = demo.getByRole('region', { name: 'Sharing outside the company' });
  await settings.getByLabel('Who can share').click();
  await demo.getByRole('option', { name: 'Whoever manages the Folder' }).click();
  asksAgain();
  await settings.getByRole('button', { name: 'Save' }).click();
  await demo.fill('#reentry-password', password); await demo.getByRole('button', { name: 'Continue' }).click();
  await demo.getByText('Saved. It holds from now on.').waitFor();
  await shot(demo, '01-settings'); await phone(demo, 'the settings', '02-settings-phone');

  // 2. A link for someone, shown once.
  await open(demo);
  const panel = demo.getByRole('region', { name: 'Shared outside' });
  await panel.getByRole('button', { name: 'Make a share link' }).click();
  const form = demo.getByRole('region', { name: 'Share v1 outside' });
  await form.getByRole('button', { name: 'Make the link' }).click();
  await form.getByText('Say who it is for.').waitFor();
  check(await form.getByLabel('Who it is for').evaluate(input => input === document.activeElement), 'what is missing has the focus');
  await form.getByLabel('Who it is for').fill('Atty. Reyes');
  await shot(demo, '03-form'); await phone(demo, 'the form', '04-form-phone');
  asksAgain();
  await form.getByRole('button', { name: 'Make the link' }).click();
  await demo.fill('#reentry-password', password); await demo.getByRole('button', { name: 'Continue' }).click();
  const copy = demo.getByRole('heading', { name: 'Copy the link now' });
  await copy.waitFor();
  const link = async () => (await demo.locator('[data-new-key]').textContent()).trim();
  const looking = await link();
  check(/\/shared\/[A-Za-z0-9]{40}$/.test(looking), 'the link is shown');
  // Once the dialog that asked for the password is gone.
  await demo.waitForFunction(() => document.activeElement?.hasAttribute('data-copy-now'), null, { timeout: 5000 }); check(true, 'and gets the focus');
  await shot(demo, '05-link'); await phone(demo, 'the link', '06-link-phone');
  await demo.reload(); await demo.waitForLoadState('networkidle');
  check(await demo.getByText('Copy the link now').count() === 0, 'and once only');
  check(await panel.getByText('Not opened yet. Made by').isVisible(), 'the page says nobody opened it');

  // 3. The notary has no account.
  const notary = await page();
  await notary.goto(looking); await notary.waitForLoadState('networkidle');
  const picture = notary.getByAltText('Page 1 of lease.pdf');
  await picture.waitFor();
  check(await picture.evaluate(image => image.complete && image.naturalWidth > 500), 'the notary sees the page');
  check(await notary.getByRole('heading', { name: 'Lease of Unit 3B', exact: true }).isVisible(), 'and what it is');
  check(await notary.getByRole('link', { name: 'Download' }).count() === 0, 'and is offered no file');
  await shot(notary, '07-opened'); await phone(notary, 'what is shared', '08-opened-phone');

  // 4. Another has a password and gives the file.
  await panel.getByRole('button', { name: 'Make a share link' }).click();
  await form.getByLabel('Who it is for').fill('The bank');
  await form.getByLabel('They can download the file').check();
  await form.getByLabel('Password (optional)').fill('short');
  await form.getByRole('button', { name: 'Make the link' }).click();
  await form.getByText('Use at least 8 characters, or leave it empty.').waitFor();
  await form.getByLabel('Password (optional)').fill('sampaguita 88');
  await form.getByRole('button', { name: 'Make the link' }).click();
  await copy.waitFor();
  const taking = await link();
  await notary.goto(taking); await notary.waitForLoadState('networkidle');
  check(!(await notary.content()).includes('Lease'), 'a link with a password says nothing of what it is for');
  await shot(notary, '09-password'); await phone(notary, 'the password', '10-password-phone');
  await notary.getByLabel('Password').fill('sampaguita'); await notary.getByRole('button', { name: 'Open' }).click();
  await notary.getByText('That is not the password of this link.').waitFor();
  await notary.getByLabel('Password').fill('sampaguita 88'); await notary.getByRole('button', { name: 'Open' }).click();
  await notary.getByRole('link', { name: 'Download' }).waitFor();
  await shot(notary, '11-with-the-file');
  const saved = notary.waitForEvent('download');
  await notary.getByRole('link', { name: 'Download' }).click();
  check(fs.readFileSync(await (await saved).path()).equals(fs.readFileSync(file)), 'the file comes as it is');

  // 5. Demo sees what was done with them, and ends the first.
  await open(demo);
  check(await panel.getByText(/^Opened once/).count() === 2, 'each was opened once');
  await demo.getByText(/Someone with the share link for The bank downloaded v1/).waitFor();
  check(await demo.getByText(/Someone with the share link for Atty. Reyes opened v1/).isVisible(), 'the Activity log says who opened what');
  const when = sql(`SELECT to_char(max(opened_at) AT TIME ZONE 'Asia/Manila', 'FMMon FMDD, HH12:MI AM') FROM share_link_openings`);
  check(await panel.getByText(`Opened once, ${when}`).first().isVisible(), 'and when');
  await shot(demo, '12-opened'); await phone(demo, 'the Document page', '13-opened-phone');
  await panel.getByRole('button', { name: 'End the link for Atty. Reyes' }).click();
  await shot(demo, '14-ending');
  await panel.getByRole('button', { name: 'Keep it' }).click();
  await panel.getByRole('button', { name: 'End the link for Atty. Reyes' }).click();
  await panel.getByRole('button', { name: 'End the link', exact: true }).click();
  await panel.getByText('Link ended. It opens nothing any more.').waitFor();
  check(await panel.getByText('Atty. Reyes').count() === 0, 'it is gone from the page');
  const gone = await notary.goto(looking); await notary.waitForLoadState('networkidle');
  check(gone.status() === 404 && await notary.getByRole('heading', { name: 'This link opens nothing' }).isVisible(), 'and opens nothing');
  await shot(notary, '15-gone');
  const never = await (await notary.request.get(`${base}/shared/${'a'.repeat(40)}`));
  check(never.status() === 404, 'like one that never was');

  // 6. Turned off, the other stops too.
  await demo.goto(`${base}/company-settings`); await demo.waitForLoadState('networkidle');
  await settings.getByLabel('Who can share').click();
  await demo.getByRole('option', { name: 'Nobody' }).click();
  await settings.getByText('Links made by someone who could not share any more open nothing').waitFor();
  await settings.getByRole('button', { name: 'Save' }).click();
  await demo.getByText('Saved. No share link opens anything any more.').waitFor();
  check((await notary.goto(taking)).status() === 404, 'the other opens nothing either');
  await open(demo);
  check(await panel.getByText('Opens nothing now').isVisible(), 'and the page says so');
  await shot(demo, '16-off');

  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
