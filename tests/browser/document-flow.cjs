const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the Document page (W2.13, D-158) for each level. Jose,
// Staff, who contributes to Finance, opens a lease from its Folder's list
// and reads every Version, the details and the changes made, with "Show
// more" by keyboard, and gets no view and no list of people. The demo admin
// also reads who opened it. Vera, a Viewer, gets the Official Version alone,
// and nothing on her page or in its data says there is a Draft or a log. All
// three pages are read on a phone. Then each action opens in place and comes
// back to the page: Jose edits the details, after a save from an older page
// is refused, and his Draft's labels; the admin marks it Official with a
// note, withdraws it with a reason and restores Version 1, has the
// text of one read again after it was read in part (W4.3), puts a Version in
// Trash, moves the Document and puts it in Trash, each returning to a Folder.
// Last, Jose uploads new Versions: a signed PDF arrives as a Draft, a program
// named .pdf is refused, and one whose Document he may no longer change when
// the checks finish is told in his Inbox. axe finds no serious issue on the
// page of any of them, or with a form open, and the details are changed and a
// Version marked with the keyboard alone.
// Needs the web server and the scan worker on a fresh database
// with the demo seed; the check adds the people, Finance and what is in it
// with `psql`.
// Usage: node tests/browser/document-flow.cjs <screenshot-dir>
const { execFileSync, spawn } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { accessible, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-document-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const finance = '01KC00000000000000000FDM01';
const lease = '01KC0000000000000000DCM101';
const permit = '01KC0000000000000000DCM102';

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
  for (const [name, email, role] of [['Jose Reyes', 'jose@acme.test', 'Staff'], ['Vera Cruz', 'vera@acme.test', 'Viewer']]) {
    sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
         SELECT '${name}', '${email}', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'
         ON CONFLICT DO NOTHING`);
    sql(`INSERT INTO memberships (company_id, user_id, role_id)
         SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = '${role}'
         WHERE u.email = '${email}' ON CONFLICT DO NOTHING`);
  }
  sql(`INSERT INTO folders (company_id, id, parent_id, name, restricted) VALUES ('${company}', '${finance}', NULL, 'Finance', false)`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRM1' || CASE name WHEN 'Staff' THEN 1 ELSE 2 END, '${finance}', id,
              CASE name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
       FROM roles WHERE company_id = '${company}' AND name IN ('Staff', 'Viewer')`);
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id, reference, document_date, amount, currency, expiry_date, sensitivity, paper_original, paper_location, paper_keeper)
       SELECT '${company}', d.id, d.title, u.id, 'filed', '${finance}', now(), t.id, d.reference, d.dated::date, d.amount, CASE WHEN d.amount IS NOT NULL THEN 'PHP' END, d.expires::date, d.label, d.paper, d.place, d.keeper
       FROM users u, (VALUES
         ('${lease}', 'contract', 'Lease of Unit 3B, ABC Realty, with the parking slot and the storage room on the roof deck', 'LC-2025-0007', '2026-12-01', 1080000.00, '2026-06-30', 'internal', 'kept', 'Cabinet B, drawer 2', 'Accounting'),
         ('${permit}', 'contract', 'Service agreement', NULL, NULL, NULL::numeric, NULL, NULL, NULL, NULL, NULL))
         AS d (id, kind, title, reference, dated, amount, expires, label, paper, place, keeper)
       JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = d.kind
       WHERE u.email = 'demo@acme.test'`);
  // A Version as versions::add leaves it, by `email`, then each of `changes`.
  const version = (n, document, email, ...changes) => {
    const id = `01KC000000000000000VR${n}`.padEnd(26, '0').slice(0, 26);
    sql(`BEGIN;
      INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
        VALUES ('${company}', '${id}', (SELECT storage_folder || '/k${n}' FROM companies WHERE id = '${company}'), repeat('a', 64), 10, 'application/pdf', 'scan.pdf');
      INSERT INTO versions (company_id, id, document_id, created_by) SELECT '${company}', '${id}', '${document}', id FROM users WHERE email = '${email}';
      ${changes.map(change => `UPDATE version_states SET ${change} WHERE version_id = '${id}';`).join(' ')} COMMIT`);
    return id;
  };
  const official = version('A1', lease, 'demo@acme.test', "revision_label = 'Signed copy'", "state = 'official'");
  const draft = version('A2', lease, 'jose@acme.test', "revision_label = 'Rev B'");
  version('B1', permit, 'demo@acme.test');
  // What the log holds of it: filed, 21 changes of a detail, one of labels, a move of the Official, a view.
  const log = (n, action, email, kind, subject, payload, more = '') => sql(`SELECT activity_add('${company}', '01KC00000000000000AC${String(n).padStart(6, '0')}', (SELECT id FROM users WHERE email = '${email}'), '${action}', '${kind}', '${subject}', '${JSON.stringify(payload)}'::jsonb${more})`);
  log(1, 'document.uploaded', 'demo@acme.test', 'document', lease, { filename: 'lease-3b.pdf', size: 10 });
  log(2, 'document.filed', 'demo@acme.test', 'document', lease, { type: 'Contract / Agreement', folder_id: finance, file_as: 'official', title: 'Lease' });
  for (let n = 1; n <= 21; n += 1) log(10 + n, 'document.details_changed', 'jose@acme.test', 'document', lease, { old: { paper_location: `Shelf ${n}` }, new: { paper_location: `Shelf ${n + 1}` } });
  log(40, 'document.details_changed', 'demo@acme.test', 'document', lease, { old: { amount: { amount: '980000.00', currency: 'PHP' }, expiry_date: null }, new: { amount: { amount: '1080000.00', currency: 'PHP' }, expiry_date: '2026-06-30' } });
  log(41, 'version.labels_changed', 'jose@acme.test', 'version', draft, { old: { revision_label: null }, new: { revision_label: 'Rev B' } });
  log(42, 'document.viewed', 'vera@acme.test', 'document', lease, {}, ", 1, '203.0.113.7', 'Chrome on Windows'");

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
  const shot = (p, name) => p.screenshot({ path: `${dir}/${name}.png`, fullPage: true });
  const open = async (p, document) => { await p.goto(`${base}/documents/${document}`); await p.waitForLoadState('networkidle'); };
  const has = async (p, text, what) => { await p.getByText(text).first().waitFor(); check(true, what); };
  const panel = (p, name) => p.getByRole('region', { name, exact: true });
  const narrow = async (p, what) => {
    await p.setViewportSize({ width: 390, height: 844 });
    check(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${what} fits a phone`);
  };

  // 1. Jose opens the lease from its Folder's list.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  await jose.goto(`${base}/folders?folder=${finance}`);
  await jose.getByRole('link', { name: /^Lease of Unit 3B/ }).click();
  await jose.waitForURL(`**/documents/${lease}`); await jose.waitForLoadState('networkidle');
  check(await jose.getByRole('link', { name: 'Folders', exact: true }).getAttribute('aria-current') === 'page', 'the side menu still says Folders');
  await has(jose, 'Official: v1', 'the page says which Version is Official');
  await has(jose, /^Expired Jun 30, 2026/, 'and that the Document has expired');
  const versions = await panel(jose, 'Versions').getByRole('listitem').allInnerTexts();
  check(versions.length === 2 && /v2 · Rev B/.test(versions[0]) && /Draft/.test(versions[0]) && /Based on v1/.test(versions[0]) && /Added by Jose Reyes/.test(versions[0]), 'Jose sees the Draft first, what it is based on and who added it');
  await has(jose, 'Cabinet B, drawer 2', 'where the paper is');
  const activity = panel(jose, 'Activity');
  const entries = () => activity.locator('ol > li');
  check(await entries().count() === 20, 'the newest 20 entries');
  await has(activity, 'Amount: PHP 980,000.00 → changed to PHP 1,080,000.00', 'an old and a new value').catch(async () => {
    check(/Amount: PHP 980,000\.00.*PHP 1,080,000\.00/s.test(await activity.innerText()), 'an old and a new value');
  });
  check(!/viewed|203\.0\.113\.7/.test(await jose.content()), 'who opened it is not told to someone who contributes');
  check(await jose.getByText('Everyone who can open it').count() === 0, 'nor who can open it');
  await shot(jose, '01-contribute'); await accessible(jose, 'the page of someone who contributes');
  await activity.getByRole('button', { name: 'Show more' }).focus(); await jose.keyboard.press('Enter');
  await activity.getByText('filed it in Finance as Contract / Agreement, Official').waitFor();
  check(await entries().count() === 25, '“Show more” brings the rest');
  check(await jose.evaluate(() => document.activeElement?.matches('#activity-entries > li:nth-child(21)')), 'and focus goes to the first of them');
  check(await activity.getByRole('button', { name: 'Show more' }).count() === 0, 'with nothing more to show');
  await jose.getByText('Why can I open this?').click();
  await has(jose, /Staff/, 'why he can open it');
  await narrow(jose, 'his page'); await shot(jose, '02-contribute-phone'); await accessible(jose, 'that page on a phone');
  await jose.getByRole('link', { name: 'Back to Finance' }).click(); await jose.waitForURL(/folders\?folder=/);
  check(true, 'and the way back is the Folder');

  // 2. The admin manages every Folder: also who opened it, and who can.
  const admin = await page();
  await signIn(admin, 'demo@acme.test'); await open(admin, lease);
  await has(panel(admin, 'Activity'), 'viewed v1', 'the admin sees who opened it');
  await has(admin, 'Chrome on Windows · 203.0.113.7', 'and from where');
  await admin.getByText('Everyone who can open it').click();
  await has(admin, 'jose@acme.test', 'and everyone who can');
  await shot(admin, '03-manage');

  // 3. Vera views: the Official Version alone, and no sign of more.
  const vera = await page();
  await signIn(vera, 'vera@acme.test'); await open(vera, lease);
  await has(panel(vera, 'Official Version'), 'v1 · Signed copy', 'Vera gets the Official Version');
  check(await vera.getByRole('link', { name: 'Download' }).count() === 0, 'and no button to download it, which her role does not allow');
  const hers = await vera.content();
  const sign = hers.match(/.{0,40}(?:Draft|Rev B|Activity|based_on|superseded).{0,40}/i);
  if (sign) console.log('a sign:', sign[0]);
  check(!/Draft|draft|Rev B|Activity|based_on|superseded/i.test(hers), 'nothing in her page or its data says there is a Draft or a log');
  check(!hers.includes(draft) && !hers.includes(official), 'nor gives a Version’s key');
  await shot(vera, '04-view'); await accessible(vera, 'the page of someone with View'); await narrow(vera, 'her page'); await shot(vera, '05-view-phone'); await accessible(vera, 'that page on a phone');
  await open(vera, permit);
  await has(vera, 'This Document has no Official Version now.', 'one with only a Draft says there is no Official Version');
  check(!/draft/i.test(await vera.content()), 'and not why');
  await shot(vera, '06-no-official-phone');

  // 4. Jose changes the details in place; a save from an older page is refused.
  await jose.setViewportSize({ width: 1440, height: 900 }); await open(jose, lease);
  check(await jose.getByRole('button', { name: 'Move', exact: true }).count() === 0, 'Jose gets no Move, which he may not do');
  const said = async (p, text) => { await p.getByRole('status').filter({ hasText: text }).waitFor(); check(true, `“${text}”`); };
  const edit = jose.getByRole('region', { name: 'Edit details' });
  await jose.getByRole('button', { name: 'Edit details' }).click();
  check(await jose.evaluate(() => document.activeElement?.id) === 'edit-title', 'the form opens with focus on the title');
  await jose.keyboard.press('Escape'); await edit.waitFor({ state: 'detached' });
  await jose.waitForFunction(() => document.activeElement?.textContent === 'Edit details');
  check(true, 'Escape closes it and gives focus back to its button');
  await jose.keyboard.press('Enter'); await edit.waitFor();
  sql(`UPDATE documents SET reference = 'LC-2025-0008' WHERE id = '${lease}'`);
  await jose.fill('#edit-reference', 'LC-MINE'); await edit.getByRole('button', { name: 'Save details' }).click();
  await edit.getByRole('alert').waitFor(); await shot(jose, '07-stale'); await accessible(jose, 'the form after a save from an older page');
  await edit.getByRole('button', { name: /^Start again/ }).click();
  check(await jose.inputValue('#edit-reference') === 'LC-2025-0008', 'a save from an older page is refused, and he starts again from what is there');
  await jose.fill('#edit-reference', 'LC-2025-0009'); await jose.fill('#edit-amount', '1.234');
  await edit.getByRole('button', { name: 'Save details' }).click();
  await edit.getByText('Enter the amount as a number, such as 1,234.50.').waitFor(); check(true, 'an amount that does not fit is told at its field');
  await jose.fill('#edit-amount', '1,090,000'); await edit.getByLabel('Parties').fill('ABC Realty, Dela Cruz Trading');
  await narrow(jose, 'the form'); await shot(jose, '08-edit-phone'); await accessible(jose, 'the Edit details form on a phone'); await jose.setViewportSize({ width: 1440, height: 900 }); await shot(jose, '09-edit'); await accessible(jose, 'the Edit details form');
  await edit.getByRole('button', { name: 'Save details' }).click(); await said(jose, 'Details saved.');
  await has(panel(jose, 'Details'), 'PHP 1,090,000.00', 'the page shows the new amount');
  await has(panel(jose, 'Activity'), 'Reference: LC-2025-0008 → changed to LC-2025-0009', 'and the log both').catch(() => check(false, 'the log says what changed'));
  await jose.getByRole('button', { name: 'Edit labels, v2' }).click(); await jose.fill('#version-revision', 'Rev C'); await jose.keyboard.press('Enter');
  await said(jose, 'Version labels saved.'); await has(panel(jose, 'Versions'), 'v2 · Rev C', 'and the Draft its new label');
  check(await jose.getByRole('button', { name: 'Edit labels, v1' }).count() === 0, 'the Official’s labels are not his to change');

  // 5. The admin marks, withdraws, restores.
  await open(admin, lease);
  await admin.getByRole('button', { name: 'Mark v2 Official' }).click();
  await has(admin, 'v1 becomes Superseded, and people with View will see v2 instead.', 'marking says what it changes');
  await admin.fill('#version-note', 'Signed by both'); await shot(admin, '10-mark'); await accessible(admin, 'the Mark Official form');
  await admin.getByRole('button', { name: 'Mark Official', exact: true }).click(); await said(admin, 'Version marked Official.');
  await has(admin, 'Official: v2', 'Version 2 is the Official one'); await has(admin, 'Note: Signed by both', 'with the note');
  // The form gives the focus back once it has faded out.
  check(await admin.waitForFunction(() => document.activeElement?.tagName === 'H1', null, { timeout: 5000 }).then(() => true, () => false), 'its button is gone, so focus goes to the title');
  await open(vera, lease); await has(panel(vera, 'Official Version'), 'v2 · Rev C', 'and Vera sees it');
  await admin.getByRole('button', { name: 'Withdraw, v2' }).click();
  const withdraw = admin.getByRole('region', { name: 'Withdraw v2' });
  check(await withdraw.getByRole('button', { name: 'Withdraw v2' }).isDisabled(), 'withdrawing needs a reason');
  await admin.fill('#version-reason', 'Wrong page 3'); await withdraw.getByRole('button', { name: 'Withdraw v2' }).click();
  await said(admin, 'Version withdrawn.'); await has(admin, 'Reason: Wrong page 3', 'which the Version then shows');
  await admin.getByRole('button', { name: 'Restore as Official, v1' }).click();
  await admin.getByRole('region', { name: 'Restore v1 as Official' }).getByRole('button', { name: 'Restore as Official' }).click();
  await said(admin, 'Version marked Official.'); await has(admin, 'Official: v1', 'Version 1 is Official again');
  await admin.getByRole('button', { name: 'Move to Trash, v2' }).click(); await shot(admin, '11-trash-version'); await accessible(admin, 'the Trash question');
  await admin.getByRole('region', { name: 'Move v2 to Trash?' }).getByRole('button', { name: 'Move to Trash' }).click();
  await said(admin, 'Version moved to Trash.'); check(await panel(admin, 'Versions').getByRole('listitem').count() === 1, 'one Version is left');

  // The text of a very long one is read in part, and once more when asked (W4.3).
  sql(`INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ('${company}', '${official}', 'read', 2400, 2000)`);
  await open(vera, lease); await has(vera, 'Search finds words on its first 2,000 pages only.', 'Vera is told that only part of it can be searched');
  await open(admin, lease); await has(admin, 'Partly searchable', 'and so is the admin');
  await narrow(admin, 'the page of one read in part'); await shot(admin, '11b-in-part-phone'); await admin.setViewportSize({ width: 1440, height: 900 });
  await admin.getByRole('button', { name: 'Read text again, v1' }).click();
  const again = admin.getByRole('region', { name: 'Read the text of v1 again?' });
  await again.waitFor(); await shot(admin, '11c-read-again'); await accessible(admin, 'the question before reading again');
  await again.getByRole('button', { name: 'Read again' }).click();
  await said(admin, 'The text is being read again.'); await has(panel(admin, 'Activity'), 'had the text of v1 read again', 'the log says who asked');
  check(await admin.getByRole('button', { name: 'Read text again, v1' }).count() === 0, 'and it cannot be asked for twice');

  // The same with the keyboard alone: nothing is clicked.
  await open(jose, permit);
  await reach(jose, jose.getByRole('button', { name: 'Edit details' }), 'Edit details'); await jose.keyboard.press('Enter');
  await edit.waitFor(); await jose.keyboard.press('End'); await jose.keyboard.type(', signed');
  await reach(jose, edit.getByRole('radio', { name: 'Not recorded' }), 'the paper’s answers'); await jose.keyboard.press('ArrowRight');
  await jose.waitForFunction(() => document.activeElement?.textContent === 'We keep it'); await jose.keyboard.press('Space');
  await reach(jose, edit.getByRole('button', { name: 'Save details' }), 'Save details'); await jose.keyboard.press('Enter');
  await said(jose, 'Details saved.'); await jose.getByRole('heading', { level: 1, name: 'Service agreement, signed' }).waitFor();
  await has(panel(jose, 'Details'), 'We keep it', 'the details are changed by keyboard');
  await open(admin, permit);
  await reach(admin, admin.getByRole('button', { name: 'Mark v1 Official' }), 'the main button'); await admin.keyboard.press('Enter');
  await admin.locator('#version-note').waitFor(); await admin.keyboard.type('Checked');
  await reach(admin, admin.getByRole('button', { name: 'Mark Official', exact: true }), 'the form’s own'); await admin.keyboard.press('Enter');
  await said(admin, 'Version marked Official.');
  // Its button is gone, so the focus goes to the title first.
  await admin.waitForFunction(() => document.activeElement?.tagName === 'H1');
  await reach(admin, admin.getByRole('button', { name: 'Withdraw, v1' }), 'Withdraw'); await admin.keyboard.press('Enter');
  await admin.locator('#version-reason').waitFor(); await admin.keyboard.type('Only a test');
  await reach(admin, withdraw.or(admin.getByRole('region', { name: 'Withdraw v1' })).getByRole('button', { name: 'Withdraw v1' }), 'its confirmation'); await admin.keyboard.press('Enter');
  await said(admin, 'Version withdrawn.');
  await open(admin, lease);

  // 6. The whole Document: moved, then to Trash, each back to a Folder.
  await admin.getByRole('button', { name: 'Move', exact: true }).click();
  await admin.getByRole('region', { name: 'Move this Document' }).getByRole('combobox').click();
  await admin.getByRole('option', { name: 'General' }).click(); await admin.getByRole('button', { name: 'Move Document' }).click();
  await admin.waitForURL(/folders\?folder=/); await has(admin, 'Document moved.', 'moved, he is in the Folder it went to');
  await admin.getByRole('link', { name: /^Lease of Unit 3B/ }).click(); await admin.waitForURL(`**/documents/${lease}`);
  await admin.getByRole('button', { name: 'Move to Trash', exact: true }).click(); await shot(admin, '12-trash');
  await admin.getByRole('region', { name: 'Move this Document to Trash?' }).getByRole('button', { name: 'Move to Trash' }).click();
  await admin.waitForURL(/folders\?folder=/); await has(admin, 'Document moved to Trash.', 'and in Trash, he is back in its Folder');

  // 7. Jose uploads new Versions of the other Document.
  const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-files-'));
  const file = (name, bytes) => { fs.writeFileSync(path.join(files, name), bytes); return path.join(files, name); };
  await open(jose, permit);
  const upload = async chosen => {
    const chooser = jose.waitForEvent('filechooser');
    await jose.getByRole('button', { name: 'Upload new version' }).focus(); await jose.keyboard.press('Enter');
    await (await chooser).setFiles(chosen);
  };
  await upload(file('agreement-rev-b.pdf', fs.readFileSync(path.join(__dirname, '../files/signed.pdf'))));
  await jose.getByText('agreement-rev-b.pdf was added as a Draft.').waitFor({ timeout: 30000 }); check(true, 'a new Version is checked and added as a Draft');
  const newest = await panel(jose, 'Versions').getByRole('listitem').first().innerText();
  check(/v2/.test(newest) && /Draft/.test(newest) && /Added by Jose Reyes/.test(newest) && /Digital signature intact/.test(newest) && !/valid/i.test(newest), 'Version 2, by Jose, with its digital signature intact');
  await has(panel(jose, 'Activity'), 'added v2 from agreement-rev-b.pdf', 'and in the Activity log');
  // The file itself (W3.6, D-192), the same as he sent.
  const saving = jose.waitForEvent('download');
  await jose.getByRole('link', { name: 'Download, v2' }).focus(); await jose.keyboard.press('Enter');
  const saved = await saving;
  check(saved.suggestedFilename() === 'agreement-rev-b.pdf' && fs.readFileSync(await saved.path()).equals(fs.readFileSync(path.join(__dirname, '../files/signed.pdf'))), 'he downloads it, unchanged and under its own name');
  check(sql(`SELECT count(*) FROM activity_log WHERE action = 'document.downloaded' AND subject_id = '${permit}' AND version = 2`) === '1', 'and that is in the log once');
  await upload(file('payment.pdf', Buffer.concat([Buffer.from([0x4d, 0x5a, 0x90, 0x00, 0x03]), Buffer.alloc(5000)])));
  await jose.getByText(/^Not added\. /).waitFor({ timeout: 30000 }); check(true, 'a program named .pdf is refused, with the reason');
  check(await panel(jose, 'Versions').getByRole('listitem').count() === 2, 'and adds no Version');
  await shot(jose, '13-upload'); await accessible(jose, 'a refused file'); await narrow(jose, 'a page with a refused file'); await shot(jose, '14-upload-phone');
  await open(vera, permit); check(!/draft|agreement-rev-b|payment\.pdf|arriving/i.test(await vera.content()), 'Vera is told of neither');
  // The night's check (W5.3): the worker reads his file again. That of
  // Version 1 was never stored, which is what a file that is gone looks like.
  execFileSync('./target/debug/recordant', ['fixity:check', company]);
  for (let n = 0; sql(`SELECT count(DISTINCT version_id) FROM fixity_checks WHERE version_id IN (SELECT id FROM versions WHERE document_id = '${permit}')`) !== '2'; n += 1) {
    if (n === 60) throw new Error('failed: the worker did not check the files');
    await jose.waitForTimeout(250);
  }
  await jose.setViewportSize({ width: 1440, height: 900 }); await open(jose, permit);
  const [second, firstOne] = [0, 1].map((n) => panel(jose, 'Versions').getByRole('listitem').nth(n));
  check(/Integrity last verified [A-Z][a-z]{2} \d+, \d{4}/.test(await second.innerText()), 'the page says when his file was last verified');
  check(/no longer exactly what was stored/.test(await firstOne.innerText()) && await jose.getByRole('link', { name: 'Download, v1' }).count() === 0 && await jose.getByRole('link', { name: 'Download, v2' }).count() === 1, 'and that the file of v1 is not as it was, which nobody can download');
  await has(panel(jose, 'Activity'), 'A check found that the stored file of v1 is gone', 'the log says so too');
  await shot(jose, '14b-verified'); await accessible(jose, 'a file that is not as it was'); await narrow(jose, 'the page with it'); await shot(jose, '14c-verified-phone');
  // A file whose checks end while the page is being read is still found: the
  // page is held where it reads its Facts, after the Versions, and the file
  // becomes one meanwhile.
  sql(`INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, for_document_id)
       SELECT c.id, '01KC0000000000000000VPN001', u.id, 'between.pdf', 'application/pdf', 10, storage_folder || '/sent', 'between', 'quarantined', '${permit}' FROM users u, companies c WHERE u.email = 'jose@acme.test' AND c.id = '${company}'`);
  // No preview is on its way, which the page would ask for too.
  sql(`INSERT INTO previews (company_id, version_id, pages, ready, problem) SELECT company_id, id, 0, 0, 'unreadable' FROM versions WHERE document_id = '${permit}' ON CONFLICT DO NOTHING`);
  await jose.setViewportSize({ width: 1440, height: 900 }); await open(jose, permit);
  const before = await jose.getByRole('button', { name: /^Preview v/ }).count();
  const between = spawn('psql', [db, '-v', 'ON_ERROR_STOP=1', '-qc', `
    BEGIN; LOCK TABLE facts IN ACCESS EXCLUSIVE MODE; SELECT pg_sleep(3);
    INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
      SELECT id, '01KC000000000000000VRB9000', storage_folder || '/between', repeat('b', 64), 10, 'application/pdf', 'between.pdf' FROM companies WHERE id = '${company}';
    INSERT INTO versions (company_id, id, document_id, created_by) SELECT '${company}', '01KC000000000000000VRB9000', '${permit}', id FROM users WHERE email = 'jose@acme.test';
    UPDATE uploads SET status = 'clean', document_id = '${permit}' WHERE filename = 'between.pdf'; COMMIT`], { stdio: ['ignore', 'ignore', 'inherit'] });
  check(await new Promise((resolve) => between.on('exit', resolve)) === 0, 'a file became a Version while the page was read');
  await jose.getByText('between.pdf was added as a Draft.').waitFor();
  await jose.waitForFunction((n) => [...document.querySelectorAll('button')].filter((one) => /^Preview v/.test(one.getAttribute('aria-label') ?? '')).length > n, before);
  check(true, 'and the page has it');

  // Sent whole, and stopped just before it is finished.
  let resume; const held = new Promise(resolve => { resume = resolve; });
  let sent; const whole = new Promise(resolve => { sent = resolve; });
  await jose.route('**/uploads/*/complete', async route => { sent(); await held; await route.continue(); });
  await upload(file('late.pdf', Buffer.concat([Buffer.from('%PDF-1.7\n'), Buffer.alloc(3000, 'z')])));
  await jose.getByText('late.pdf').waitFor(); await whole;
  sql(`DELETE FROM folder_grants WHERE folder_id = '${finance}' AND role_id = (SELECT id FROM roles WHERE company_id = '${company}' AND name = 'Staff')`);
  resume(); await jose.getByText('This page is not here, or you cannot open it.').waitFor({ timeout: 30000 }); await shot(jose, '16-lost'); await accessible(jose, 'the page that is not there');
  check(true, 'his page then says he cannot open it');
  await jose.setViewportSize({ width: 1440, height: 900 }); await jose.goto(`${base}/inbox`); await jose.waitForLoadState('networkidle');
  // The check may still be running, and tells him here once it is done.
  for (let n = 0; n < 20 && !(await jose.getByText('late.pdf').count()); n += 1) { await jose.waitForTimeout(1000); await jose.reload(); await jose.waitForLoadState('networkidle'); }
  await has(jose, 'You can no longer add Versions to this Document.', 'one who lost the Folder meanwhile reads why in his Inbox');
  await jose.setViewportSize({ width: 1440, height: 900 }); await shot(jose, '15-inbox');
  await admin.goto(`${base}/inbox`); await admin.waitForLoadState('networkidle');
  check(!/late\.pdf|payment\.pdf/.test(await admin.content()), 'and the admin, who reviews the Inbox, is not told of his Versions there');

  console.log('page errors:', JSON.stringify(errs));
  await b.close();
  if (errs.length) process.exit(1);
})().catch(e => { console.error(e); process.exit(1); });
