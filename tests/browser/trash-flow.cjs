const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of Trash and permanent delete (W2.10, D-155): the demo admin
// finds a trashed Document and one Version of another on the Trash page and
// restores the Version; deletes the Document permanently from the keyboard,
// choosing a category and a reason, with her password asked for in between
// and nothing typed twice. Jose, Staff, manages the Folder: he may restore
// but gets no Delete permanently. Vera, a Viewer, gets the same page as for
// an empty Trash. Jose finds what is there by its words (W9.3). The page and its
// dialog are checked on a phone.
// Needs the web server on a fresh
// database with the demo seed; the check adds the people, the Folder and
// what is in Trash with `psql` (the Move to Trash buttons come with W2.13).
// Usage: node tests/browser/trash-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-trash-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const leases = '01KC00000000000000000FDM01';
const permit = '01KC00000000000000000DCM01';
const lease = '01KC00000000000000000DCM02';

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

(async () => {
  // Leases: Jose manages it. In it, a trashed permit, and a lease whose
  // second Version is in Trash.
  for (const [name, email, role] of [['Jose Reyes', 'jose@acme.test', 'Staff'], ['Vera Cruz', 'vera@acme.test', 'Viewer']]) {
    sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
         SELECT '${name}', '${email}', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'
         ON CONFLICT DO NOTHING`);
    sql(`INSERT INTO memberships (company_id, user_id, role_id)
         SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = '${role}'
         WHERE u.email = '${email}' ON CONFLICT DO NOTHING`);
  }
  sql(`INSERT INTO folders (company_id, id, name) VALUES ('${company}', '${leases}', 'Leases')`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
       SELECT '${company}', '01KC00000000000000000GRM01', '${leases}', id, 'manage' FROM users WHERE email = 'jose@acme.test'`);
  for (const [id, title, count] of [[permit, 'Mayor’s permit for the Quezon City branch and its two warehouses, 2025', 1], [lease, 'Lease contract, Unit 3B', 2]]) {
    sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
         SELECT '${company}', '${id}', '${title}', u.id, 'filed', '${leases}', now(), t.id
         FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract'
         WHERE u.email = 'demo@acme.test'`);
    for (let n = 1; n <= count; n++) {
      const version = `${id.slice(0, 21)}VR${id.slice(-1)}M${n}`;
      sql(`BEGIN;
           INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
             VALUES ('${company}', '${version}', (SELECT storage_folder || '/trash-${version}' FROM companies WHERE id = '${company}'), repeat('a', 64), 10, 'application/pdf', 'scan.pdf');
           INSERT INTO versions (company_id, id, document_id, created_by)
             SELECT '${company}', '${version}', '${id}', id FROM users WHERE email = 'demo@acme.test';
           COMMIT`);
    }
  }
  sql(`UPDATE version_states SET trashed_at = now() - interval '1 day', trashed_by = (SELECT id FROM users WHERE email = 'demo@acme.test')
       WHERE document_id = '${lease}' AND version_id = (SELECT id FROM versions WHERE document_id = '${lease}' AND number = 2)`);
  sql(`UPDATE documents SET trashed_at = now(), trashed_by = (SELECT id FROM users WHERE email = 'jose@acme.test') WHERE id = '${permit}'`);
  sql(`INSERT INTO version_texts (company_id, version_id, state, pages, pages_done)
       SELECT company_id, id, 'read', 1, 1 FROM versions WHERE document_id = '${lease}' AND number = 2`);
  sql(`INSERT INTO page_texts (company_id, version_id, page, body, read_from)
       SELECT company_id, id, 1, 'The rent escalation is five percent a year.', 'file' FROM versions WHERE document_id = '${lease}' AND number = 2`);

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function page(width = 1440, height = 900) {
    const context = await b.newContext({ viewport: { width, height }, deviceScaleFactor: scale });
    const p = await context.newPage();
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
    return p;
  }
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);
  const open = async p => { await p.goto(`${base}/trash`); await p.waitForLoadState('networkidle'); };
  const rows = p => p.getByRole('table').getByRole('rowgroup').nth(1).getByRole('row');
  const permitRow = p => p.getByRole('row', { name: /Mayor’s permit/ });

  // 1. Vera sees what an empty Trash shows, and no hint of what is there.
  const vera = await page();
  await signIn(vera, 'vera@acme.test');
  await vera.getByRole('link', { name: 'Trash' }).click();
  await vera.waitForURL('**/trash');
  check(await vera.getByRole('heading', { name: 'Nothing here for you to restore' }).isVisible(), 'Vera reaches Trash from the sidebar and has nothing to restore');
  check(!/permit|Lease contract|jose@acme\.test/.test(await vera.content()), 'and nothing on her page names what is there');
  check(await vera.getByRole('searchbox').count() === 0, 'and she is offered no search in it');
  await shot(vera, '01-empty');

  // 2. Jose manages the Folder: both items, Restore, and no permanent delete.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  await open(jose);
  check(await rows(jose).count() === 2, 'Jose sees both items');
  check(await jose.getByRole('button', { name: /permanently/ }).count() === 0, 'and no Delete permanently');

  // 2b. He searches in Trash with the keyboard alone (W9.3): by a detail, by
  // what a file says, and for what is not there.
  const sought = jose.getByRole('searchbox', { name: 'Words to look for in Trash' });
  await sought.focus();
  await jose.keyboard.type('warehouses'); await jose.keyboard.press('Enter');
  await jose.getByText('1 item in Trash for “warehouses”').waitFor();
  check(await permitRow(jose).count() === 1 && await rows(jose).count() === 1, 'a word of the title finds the permit alone');
  await sought.fill('rent escalation'); await jose.keyboard.press('Enter');
  await jose.getByText('1 item in Trash for “rent escalation”').waitFor();
  check(/v2 of Lease contract, Unit 3B/.test(await rows(jose).first().textContent()), 'words of its file find the Version');
  check(jose.url() === `${base}/trash`, 'the address says nothing of what was typed');
  await shot(jose, '02b-search');
  await sought.fill('gneiss'); await jose.keyboard.press('Enter');
  await jose.getByRole('heading', { name: 'Nothing in Trash matches' }).waitFor();
  await shot(jose, '02c-nothing');
  await jose.getByRole('link', { name: 'Show everything' }).click();
  await jose.getByText('for “gneiss”').waitFor({ state: 'detached' });
  check(await rows(jose).count() === 2 && await sought.inputValue() === '', 'and everything is a click away');

  // 3. The admin restores the Version.
  const demo = await page();
  await signIn(demo, 'demo@acme.test');
  await open(demo);
  const first = await rows(demo).first().textContent();
  check(first.includes('Mayor’s permit') && first.includes('Leases') && first.includes('by Jose Reyes') && /\w{3} \d+, 20\d\d/.test(first), 'the latest comes first, with its Folder, who moved it and the date with its year');
  await shot(demo, '02-items');
  await demo.getByRole('button', { name: 'Restore v2 of Lease contract, Unit 3B', exact: true }).click();
  await demo.getByText('Version restored to its Document.', { exact: true }).waitFor();
  check(await rows(demo).count() === 1, 'the Version is restored and leaves the page');
  check(sql(`SELECT count(*) FROM version_states WHERE document_id = '${lease}' AND trashed_at IS NULL`) === '2', 'and the Document has both Versions again');

  // 4. She deletes the permit from the keyboard; the password is asked for
  // after ten minutes, and what she typed is still there.
  await permitRow(demo).getByRole('button', { name: /permanently/ }).focus();
  await demo.keyboard.press('Enter');
  const dialog = demo.getByRole('dialog', { name: /^Delete Mayor’s permit/ });
  await dialog.waitFor();
  const confirm = dialog.getByRole('button', { name: 'Delete permanently' });
  check(await confirm.isDisabled(), 'nothing can be deleted without a category and a reason');
  check(await dialog.getByText('It may be recoverable for up to 120 days. Ask Recordant support.').isVisible(), 'a clean-up says what recovery there may be');
  check(await dialog.getByText(/can never be recovered/).count() === 2, 'and the other two say there is none');
  await dialog.getByRole('radio', { name: 'Data-subject erasure' }).check();
  check(await dialog.getByText('The Activity log keeps it, so leave the person’s name out.').isVisible(), 'an erasure warns about names in the reason');
  await dialog.getByRole('radio', { name: 'Clean-up or mistake' }).check();
  await dialog.getByLabel('Reason').fill('Filed twice');
  await shot(demo, '03-dialog');
  // Age the session's re-entry as ten minutes passing would.
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await dialog.getByLabel('Reason').press('Tab'); await demo.keyboard.press('Tab');
  check(await confirm.evaluate(el => el === document.activeElement), 'Tab reaches Delete permanently');
  await demo.keyboard.press('Enter');
  await demo.getByRole('dialog', { name: 'Enter your password to continue' }).waitFor();
  check(await demo.getByRole('dialog').count() === 1, 'the password is asked for, in one dialog at a time');
  await shot(demo, '04-password');
  await demo.keyboard.type(password); await demo.keyboard.press('Enter');
  await demo.getByText('Document deleted permanently.', { exact: true }).waitFor();
  check(sql(`SELECT count(*) FROM documents WHERE id = '${permit}'`) === '0', 'the password alone finishes it: the Document is gone');
  check(sql(`SELECT payload ->> 'category' || '|' || (payload ->> 'reason') FROM activity_payloads p JOIN activity_log l ON l.id = p.entry_id
             WHERE l.action = 'document.permanently_deleted'`) === 'clean_up|Filed twice', 'and the log holds why');
  check(await demo.getByRole('heading', { name: 'Nothing here for you to restore' }).isVisible(), 'Trash is empty again');
  await shot(demo, '05-deleted');

  // 5. On a phone the page and the dialog fit.
  sql(`UPDATE documents SET trashed_at = now(), trashed_by = (SELECT id FROM users WHERE email = 'jose@acme.test') WHERE id = '${lease}'`);
  const phone = await page(390, 844);
  await phone.context().addCookies(await demo.context().cookies());
  await open(phone);
  const fits = p => p.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
  check(await fits(phone), 'the page does not scroll sideways on a phone');
  for (const what of ['Restore Lease contract, Unit 3B', 'Delete permanently: Lease contract, Unit 3B']) {
    const button = await phone.getByRole('button', { name: what }).boundingBox();
    check(button.x >= 0 && button.x + button.width <= 390, `"${what}" is in sight on it`);
  }
  await shot(phone, '06-phone');
  await phone.getByRole('button', { name: 'Delete permanently: Lease contract, Unit 3B' }).click();
  const small = await phone.getByRole('dialog').boundingBox();
  check(small.x >= 0 && small.x + small.width <= 390 && small.y >= 0 && small.y + small.height <= 844, 'the dialog fits on it');
  await pictured(phone, `${dir}/07-phone-dialog.png`, { fullPage: false });

  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e.message); process.exit(1); });
