const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of related Documents and the out-of-date Draft (W9.2, D-166).
// Jose, Staff, who contributes to Finance and manages Payroll, says from an
// addendum that it amends the lease, with the keyboard alone, and finds it on
// the lease's page the other way round. He relates a Document in Payroll to
// the lease too, which Vera, a Viewer of Finance, never sees. He removes the
// amendment again. Then the demo admin marks Version 2 of the lease Official,
// and Version 3, based on Version 1, says it is out of date, on its row and
// where it would be marked Official. axe finds no serious issue, and the page
// is read on a phone. Needs
// the web server on a fresh database with the demo seed; the check adds the
// people, the Folders and the Documents with `psql`.
// Usage: node tests/browser/related-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { accessible, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-related-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const finance = '01KC00000000000000000FDR01';
const payroll = '01KC00000000000000000FDR02';
const lease = '01KC0000000000000000DCR101';
const addendum = '01KC0000000000000000DCR102';
const salaries = '01KC0000000000000000DCR103';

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
  sql(`INSERT INTO folders (company_id, id, name, restricted) VALUES ('${company}', '${finance}', 'Finance', false), ('${company}', '${payroll}', 'Payroll', true)`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRR1' || CASE name WHEN 'Staff' THEN 1 ELSE 2 END, '${finance}', id,
              CASE name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
       FROM roles WHERE company_id = '${company}' AND name IN ('Staff', 'Viewer')`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
       SELECT '${company}', '01KC00000000000000000GRR21', '${payroll}', id, 'manage' FROM users WHERE email = 'jose@acme.test'`);
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id, reference, document_date)
       SELECT '${company}', d.id, d.title, u.id, 'filed', d.folder, now(), t.id, d.reference, d.dated::date
       FROM users u, (VALUES
         ('${lease}', '${finance}', 'Lease of Unit 3B, ABC Realty, with the parking slot and the storage room on the roof deck', 'LC-2025-0007', '2025-12-01'),
         ('${addendum}', '${finance}', 'Addendum to the lease', NULL, '2026-06-01'),
         ('${salaries}', '${payroll}', 'Salaries paid as rent', NULL, NULL)) AS d (id, folder, title, reference, dated)
       JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract'
       WHERE u.email = 'demo@acme.test'`);
  // A Version as versions::add leaves it, then its state.
  const version = (n, document, state) => {
    const id = `01KC000000000000000VR${n}`.padEnd(26, '0').slice(0, 26);
    sql(`BEGIN;
      INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
        VALUES ('${company}', '${id}', (SELECT storage_folder || '/k${n}' FROM companies WHERE id = '${company}'), repeat('a', 64), 10, 'application/pdf', 'scan.pdf');
      INSERT INTO versions (company_id, id, document_id, created_by) SELECT '${company}', '${id}', '${document}', id FROM users WHERE email = 'jose@acme.test';
      ${state ? `UPDATE version_states SET state = '${state}' WHERE version_id = '${id}';` : ''} COMMIT`);
  };
  version('C1', lease, 'official'); version('C2', lease); version('C3', lease);
  version('D1', addendum, 'official'); version('E1', salaries, 'official');

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function page(width = 1440, height = 900) {
    const context = await b.newContext({ viewport: { width, height }, deviceScaleFactor: scale });
    const p = await context.newPage();
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && errs.push(m.text()));
    return p;
  }
  const shot = (p, name) => p.screenshot({ path: `${dir}/${name}.png`, fullPage: true });
  const open = async (p, document) => { await p.goto(`${base}/documents/${document}`); await p.waitForLoadState('networkidle'); };
  const related = (p) => p.getByRole('region', { name: 'Related documents', exact: true });

  // 1. Jose, from the addendum, with the keyboard alone.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  await open(jose, addendum);
  await reach(jose, related(jose).getByRole('button', { name: 'Add related document' }), 'Add related document');
  await jose.keyboard.press('Enter');
  const form = jose.getByRole('region', { name: 'Add a related document' });
  await form.waitFor();
  check(await form.getByRole('combobox').evaluate(e => e === document.activeElement), 'the form opens with the focus on its first field');
  await jose.keyboard.press('Enter');
  await jose.getByRole('option', { name: 'is amended by' }).waitFor();
  await accessible(jose, 'the relations to choose from', '[role=listbox]');
  await jose.keyboard.press('Escape'); await jose.getByRole('listbox').waitFor({ state: 'hidden' });
  check(await form.isVisible(), 'Escape closes the list and not the form');
  // The focus comes back from the list a moment after it closed.
  await jose.waitForFunction(() => document.activeElement?.getAttribute('role') === 'combobox');
  await jose.keyboard.press('Tab');
  await jose.keyboard.type('nothing like it');
  await form.getByText('No Document you can open has this').waitFor();
  await jose.keyboard.press('ControlOrMeta+a'); await jose.keyboard.type('lc-2025');
  await form.getByText('1 Document found.').waitFor();
  check(await form.getByRole('button', { name: 'Add', exact: true }).isDisabled(), 'Add waits for a Document');
  await jose.keyboard.press('Tab'); await jose.keyboard.press('Space');
  await accessible(jose, 'the form with a Document chosen');
  await shot(jose, '01-form');
  await reach(jose, form.getByRole('button', { name: 'Add', exact: true }), 'Add');
  await jose.keyboard.press('Enter');
  await jose.locator('output', { hasText: 'Related document added.' }).waitFor();
  check(await related(jose).getByText('Amends', { exact: true }).isVisible(), 'the addendum says it amends');
  await shot(jose, '02-amends');

  // 2. The other way round on the lease, and one in Payroll besides.
  await related(jose).getByRole('link', { name: /Lease of Unit 3B/ }).click();
  await jose.waitForURL(`**/documents/${lease}`); await jose.waitForLoadState('networkidle');
  check(await related(jose).getByText('Amended by', { exact: true }).isVisible(), 'and the lease that it is amended');
  check(await jose.getByText('added that it is amended by “Addendum to the lease”').isVisible(), 'which its Activity says too');
  await related(jose).getByRole('button', { name: 'Add related document' }).click();
  await form.getByRole('combobox').click(); await jose.getByRole('option', { name: 'has the attachment' }).click();
  await form.getByRole('textbox').fill('salaries');
  await form.getByRole('radio', { name: /Salaries paid as rent/ }).check();
  await form.getByRole('button', { name: 'Add', exact: true }).click();
  await related(jose).getByText('Attachments', { exact: true }).waitFor();
  await accessible(jose, 'the Document page with related Documents');
  await shot(jose, '03-both');
  await jose.setViewportSize({ width: 390, height: 844 });
  check(await jose.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), 'on a phone nothing runs off the side');
  await related(jose).getByRole('button', { name: 'Add related document' }).click();
  await form.getByRole('textbox').fill('lease');
  await form.getByRole('radio').first().waitFor();
  check(await jose.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), 'nor with the form open');
  await shot(jose, '04-phone');
  await form.getByRole('button', { name: 'Cancel' }).click();
  await jose.setViewportSize({ width: 1440, height: 900 });

  // 3. Vera sees the addendum, and no sign of the other.
  const vera = await page();
  await signIn(vera, 'vera@acme.test');
  await open(vera, lease);
  check(await related(vera).getByRole('link', { name: 'Addendum to the lease' }).isVisible(), 'Vera sees the addendum');
  check(!/salaries|Attachments/i.test(await vera.content()), 'and nothing says there is another');
  check(await related(vera).getByRole('button').count() === 0, 'and she changes nothing');
  await accessible(vera, 'Vera’s page');
  await shot(vera, '05-vera');

  // 4. Removed again.
  await related(jose).getByRole('button', { name: 'Remove, amended by Addendum to the lease' }).click();
  await jose.locator('output', { hasText: 'Relation removed.' }).waitFor();
  check(await jose.getByRole('heading', { level: 1 }).evaluate(e => e === document.activeElement), 'after Remove the focus is on the title');
  await open(vera, lease);
  check(await related(vera).count() === 0, 'with none she can open, Vera has no such panel');

  // 5. Version 2 becomes Official, so Version 3 is out of date.
  const admin = await page();
  await signIn(admin, 'demo@acme.test');
  await open(admin, lease);
  check(await admin.getByText('is now Official').count() === 0, 'no Draft is out of date yet');
  await admin.getByRole('button', { name: 'Mark Official, v2' }).click();
  await admin.getByRole('button', { name: 'Mark Official', exact: true }).click();
  await admin.locator('output', { hasText: 'Version marked Official.' }).waitFor();
  check(await admin.getByText('Based on v1, but v2 is now Official', { exact: true }).isVisible(), 'v3 says what it was based on');
  await admin.getByRole('button', { name: 'Mark v3 Official' }).click();
  await admin.getByText('so check first that v3 has everything v2 changed').waitFor();
  check(true, 'and again before it is marked Official');
  await accessible(admin, 'the page with a Draft out of date');
  await shot(admin, '06-out-of-date');
  await open(vera, lease);
  check(!/Based on|Draft/.test(await vera.content()), 'Vera is told nothing of it');

  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
