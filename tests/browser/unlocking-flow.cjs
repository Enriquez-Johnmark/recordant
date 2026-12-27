const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of unlocking a file that opens only with a password (W14.7,
// D-219): someone who changes the Document gives its password in a dialog that
// says what it means, once wrong and once right; the page follows by itself;
// the copy is downloaded and taken away again. A file with a virus inside is
// closed, and a PDF with a signature is not unlocked. Someone with View who
// downloads has the copy and none of the rest. What the worker does is put
// there by hand: it needs our containers, and tests/unlocking.rs runs it.
// Needs the web server and the scan worker on a fresh database with the demo
// seed, as scripts/browser-flows.sh makes them.
// Usage: node tests/browser/unlocking-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-unlocking-'));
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
const secret = 'Blue Lamp 7';
(async () => {
  const company = sql(`SELECT company_id FROM memberships m JOIN users u ON u.id = m.user_id WHERE u.email = 'demo@acme.test'`);
  const demo = sql(`SELECT id FROM users WHERE email = 'demo@acme.test'`);
  const id = (kind, n) => `01KC0000000000000000${kind}${String(n).padStart(4, '0')}`;
  const document = id('DC', 1);
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Vera Cruz', 'vera@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Viewer' WHERE u.email = 'vera@acme.test'`);
  sql(`UPDATE roles SET abilities = array_append(abilities, 'download') WHERE company_id = '${company}' AND name = 'Viewer' AND NOT 'download' = ANY (abilities)`);
  sql(`INSERT INTO documents (company_id, id, title, status, folder_id, document_type_id, created_by, filed_by, filed_at)
       SELECT '${company}', '${document}', 'Bank statement, December 2026', 'filed', f.id, t.id, ${demo}, ${demo}, now()
       FROM folders f, document_types t WHERE f.company_id = '${company}' AND t.company_id = '${company}' AND t.name LIKE 'Contract%' LIMIT 1`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '${id('GR', 1)}', d.folder_id, r.id, 'view' FROM documents d, roles r
       WHERE d.id = '${document}' AND r.company_id = '${company}' AND r.name = 'Viewer' ON CONFLICT DO NOTHING`);
  const folder = sql(`SELECT storage_folder FROM companies WHERE id = '${company}'`);
  // The statement, one with a virus inside and one with a signature.
  for (const [n, signed] of [[1, false], [2, false], [3, true]]) {
    sql(`BEGIN; INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename, digitally_signed, unchecked)
         VALUES ('${company}', '${id('VR', n)}', '${folder}/locked-${n}', md5('${n}') || md5('${n}'), 481234, 'application/pdf', 'statement-${n}.pdf', ${signed}, 'password');
         INSERT INTO versions (company_id, id, document_id, created_by) VALUES ('${company}', '${id('VR', n)}', '${document}', ${demo}); COMMIT`);
  }
  sql(`UPDATE version_states SET state = 'official' WHERE version_id = '${id('VR', 1)}'`);
  const as = (n, set) => sql(`UPDATE unlockings SET sealed = NULL, ${set} WHERE version_id = '${id('VR', n)}'`);

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function signedIn(email) {
    const p = await (await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale, acceptDownloads: true })).newPage();
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of [45]\d\d/.test(m.text()) && errs.push(m.text()));
    await p.goto(`${base}/login`);
    await p.fill('#email', email); await p.fill('#password', password);
    await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
    await withTheApp(p);
    await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
    await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
    await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
    return p;
  }
  const p = await signedIn('demo@acme.test');
  const vera = await signedIn('vera@acme.test');
  const shot = (name, page = p) => pictured(page, `${dir}/${name}.png`);
  const version = (n) => p.getByRole('listitem').filter({ has: p.getByRole('heading', { name: `v${n}`, exact: true }) });
  const unlock = (n) => p.getByRole('button', { name: `Unlock with password, v${n}` });

  // 1. What it means is said before; nothing is sent when it is cancelled.
  await p.goto(`${base}/documents/${document}`);
  await unlock(1).waitFor();
  await version(3).getByText('This PDF contains a digital signature, so no unlocked copy is made of it.').waitFor();
  check(await unlock(3).count() === 0, 'one with a signature is not offered');
  await shot('1-locked');
  await unlock(1).focus(); await p.keyboard.press('Enter');
  const dialog = p.getByRole('dialog', { name: 'Unlock this file' });
  await dialog.getByText('Everyone who can download this Document can then download that copy.').waitFor();
  const field = dialog.getByLabel('Password of the file');
  check(await field.getAttribute('type') === 'password' && await dialog.getByRole('button', { name: 'Unlock file' }).isDisabled(), 'nothing is sent without a password');
  await shot('2-dialog');
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  check(sql('SELECT count(*) FROM unlockings') === '0', 'cancelled, nothing is asked');

  // 2. A wrong one, then the right one.
  async function give(button, word) {
    await button.click(); await field.fill(word); await field.press('Enter');
    await dialog.waitFor({ state: 'hidden' });
  }
  await give(unlock(1), 'blue lamp 7');
  await version(1).getByText('Unlocking and checking for viruses.').waitFor();
  await shot('3-waiting');
  as(1, `state = 'failed', reason = 'wrong_password'`);
  await version(1).getByText('That password does not open this file.').waitFor({ timeout: 15000 });
  check(true, 'the page says by itself that it was wrong');
  await shot('4-wrong');
  await give(p.getByRole('button', { name: 'Try again to unlock, v1' }), secret);
  await version(1).getByText('Unlocking and checking for viruses.').waitFor();
  const kept = sql(`SELECT u::text || (SELECT string_agg(payload::text, '') FROM jobs) || (SELECT string_agg(s::text, '') FROM sessions s) FROM unlockings u`);
  check(!kept.includes(secret) && !kept.includes(Buffer.from(secret).toString('hex')), 'the password is not there to read while it waits');

  // As the worker does when it has unlocked one.
  const copy = '%PDF-1.7 the statement without its password';
  execFileSync('python3', ['-c', `
import boto3, sys
boto3.client("s3", endpoint_url="http://127.0.0.1:9000", region_name="us-east-1", aws_access_key_id="dev-worker-derived", aws_secret_access_key="dev-worker-derived").put_object(
    Bucket="recordant-derived", Key=sys.argv[1], Body=sys.argv[2].encode())`, `${folder}/unlocked-1`, copy]);
  sql(`INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
       VALUES ('${company}', '${id('DV', 1)}', '${id('VR', 1)}', 'unlocked', '${folder}/unlocked-1', repeat('a', 64), ${copy.length}, 'application/pdf')`);
  as(1, `state = 'ready', reason = NULL`);
  const save = p.getByRole('link', { name: 'Download unlocked copy, v1' });
  await save.waitFor({ timeout: 15000 });
  await shot('5-ready');
  const [file] = await Promise.all([p.waitForEvent('download'), save.click()]);
  check(file.suggestedFilename() === 'statement-1 (unlocked).pdf', `its name: ${file.suggestedFilename()}`);
  check(fs.readFileSync(await file.path()).toString() === copy, 'the copy itself is saved');

  // 3. Someone with View has the copy, and neither gives a password nor removes it.
  await vera.goto(`${base}/documents/${document}`);
  await vera.getByRole('link', { name: 'Download unlocked copy, v1' }).waitFor();
  check(await vera.getByRole('button', { name: /unlock/i }).count() === 0, 'someone with View only downloads it');
  await shot('6-viewer', vera);

  // 4. A virus inside: the file is closed to everyone.
  await give(unlock(2), secret);
  as(2, `state = 'failed', reason = 'virus', virus = 'Win.Test.EICAR_HDB-1'`);
  await version(2).getByText('A virus was found in this file when it was unlocked (Win.Test.EICAR_HDB-1), so nobody can download it.').waitFor({ timeout: 15000 });
  check(await p.getByRole('link', { name: 'Download, v2' }).count() === 0, 'its own button is gone too');
  check(await version(2).getByRole('button', { name: /^Evidence pack/ }).count() === 0 && await version(1).getByRole('button', { name: /^Evidence pack/ }).count() === 1, 'nor is there an evidence pack of it');
  check(!(await version(2).textContent()).includes('could not be checked'), 'nothing beside it says otherwise');
  await shot('7-virus');

  // 5. Taken away again.
  await p.getByRole('button', { name: 'Remove unlocked copy, v1' }).click();
  const removal = p.getByRole('dialog', { name: 'Remove the unlocked copy?' });
  await removal.getByText('search no longer finds its words').waitFor();
  await shot('8-removal');
  await removal.getByRole('button', { name: 'Remove unlocked copy' }).click();
  await version(1).getByText('Removing the unlocked copy and its text.').waitFor();
  check(await save.count() === 0, 'it is gone at once');
  sql(`DELETE FROM derived_files WHERE version_id = '${id('VR', 1)}'`);
  sql(`DELETE FROM unlockings WHERE version_id = '${id('VR', 1)}'`);
  await unlock(1).waitFor({ timeout: 15000 });
  await p.reload();
  await p.getByText('removed the unlocked copy of v1').first().waitFor();
  await p.getByText('downloaded the unlocked copy of v1').first().waitFor();
  check(true, 'the Activity log says so');
  await p.setViewportSize({ width: 390, height: 844 });
  await noScroll(p, 'the Document page on a phone');
  await shot('9-phone');
  await unlock(1).click(); await dialog.waitFor();
  await shot('10-phone-dialog');
  if (errs.length) throw new Error(`errors on the page: ${errs.join('; ')}`);
  await b.close();
})().catch((error) => { console.error(error); process.exit(1); });
