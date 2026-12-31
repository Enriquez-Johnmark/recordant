const { launch, settle, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of approval chains (W10.1, D-233): Demo says who approves
// Contracts, Jose asks for the approval of a Draft, Pia and then Demo approve
// it and it is made Official; the next one is rejected, and then made Official
// without approval, which the page of Vera, who only looks, says too.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/approvals-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-approvals-'));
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

const company = '01KC0000000000000000DEM001';
const folder = '01KC00000000000000000FDAP1';
const lease = '01KC00000000000000000DCAP1';
const version = n => `01KC0000000000000000VRAP0${n}`;

(async () => {
  for (const [name, email, role] of [['Jose Reyes', 'jose@acme.test', 'Staff'], ['Pia Lim', 'pia@acme.test', 'Staff'], ['Vera Cruz', 'vera@acme.test', 'Viewer']]) {
    sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
         SELECT '${name}', '${email}', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test' ON CONFLICT DO NOTHING`);
    sql(`INSERT INTO memberships (company_id, user_id, role_id)
         SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = '${role}'
         WHERE u.email = '${email}' ON CONFLICT DO NOTHING`);
  }
  sql(`INSERT INTO folders (company_id, id, name) VALUES ('${company}', '${folder}', 'Leases')`);
  for (const [n, who, level] of [[1, 'jose', 'contribute'], [2, 'pia', 'contribute'], [3, 'vera', 'view']]) {
    sql(`INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
         SELECT '${company}', '01KC0000000000000000GRAP0${n}', '${folder}', id, '${level}' FROM users WHERE email = '${who}@acme.test'`);
  }
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
       SELECT '${company}', '${lease}', 'Lease of Unit 3B, ABC Realty, with the parking slot and the storage room on the roof deck', u.id, 'filed', '${folder}', now(), t.id
       FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract' WHERE u.email = 'jose@acme.test'`);
  const add = n => sql(`BEGIN;
       INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
         VALUES ('${company}', '${version(n)}', (SELECT storage_folder || '/approved-${n}' FROM companies WHERE id = '${company}'), repeat('a', 64), 10, 'application/pdf', 'Lease rev ${n}.pdf');
       INSERT INTO versions (company_id, id, document_id, created_by) SELECT '${company}', '${version(n)}', '${lease}', id FROM users WHERE email = 'jose@acme.test';
       COMMIT`);
  add(1);

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function signIn(email, lands) {
    const context = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
    const p = await context.newPage();
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
    await p.goto(`${base}/login`);
    await p.fill('#email', email); await p.fill('#password', password);
    await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
    await withTheApp(p);
    await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
    await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
    await p.waitForURL(`**${lands}`); await p.waitForLoadState('networkidle');
    return p;
  }
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);

  const wide = p => p.setViewportSize({ width: 1440, height: 900 });
  const phone = p => p.setViewportSize({ width: 390, height: 844 });

  const page = `${base}/documents/${lease}`;
  const press = async (p, button, then) => { await p.getByRole('button', { name: button }).first().click(); if (then) await p.getByRole('button', { name: then, exact: true }).last().click(); };

  // 1. Who approves a Contract: Pia, and then an admin.
  const demo = await signIn('demo@acme.test', '/inbox');
  const contract = sql(`SELECT id FROM document_types WHERE company_id = '${company}' AND preset_key = 'contract'`);
  await demo.goto(`${base}/document-types?type=${contract}`);
  const approval = demo.getByRole('region', { name: 'Approval', exact: true });
  check(await approval.getByText('No approval is needed.').isVisible(), 'no type needs approval at first');
  await approval.getByRole('button', { name: 'Set up approval' }).click();
  await approval.getByRole('button', { name: 'Add step' }).click();
  for (const [step, option] of [['Step 1', /^Pia Lim/], ['Step 2', 'Admin']]) {
    await approval.getByLabel(step, { exact: true }).click();
    await demo.getByRole('option', { name: option }).click(); await demo.getByRole('listbox').waitFor({ state: 'hidden' });
  }
  await shot(demo, '01-steps');
  await phone(demo); await noScroll(demo, 'the form for the steps'); await shot(demo, '02-steps-phone'); await wide(demo);
  await approval.getByRole('button', { name: 'Save steps' }).click();
  await approval.getByRole('button', { name: 'Edit approval steps' }).waitFor();
  check(await approval.getByRole('listitem').count() === 2, 'the type has two steps');
  await shot(demo, '03-saved');

  // 2. Jose asks for the approval of the Draft.
  const jose = await signIn('jose@acme.test', '/inbox');
  await jose.goto(page);
  await press(jose, /^Ask for approval/);
  await shot(jose, '04-ask');
  // The same page open twice: the second is refused, and says why.
  const late = await jose.context().newPage();
  await late.goto(page); await press(late, /^Ask for approval/);
  await jose.getByRole('button', { name: 'Ask for approval', exact: true }).last().click();
  await jose.getByText('Pia Lim: their turn').waitFor();
  check(await jose.getByText('Admin: after that').isVisible(), 'the page says whose turn it is, and who comes after');
  await late.getByRole('button', { name: 'Ask for approval', exact: true }).last().click();
  await late.getByText('This Version is waiting for approval already.').waitFor();
  await late.close();
  await shot(jose, '05-asked');

  // 3. Pia finds it among her requests, and approves it.
  const pia = await signIn('pia@acme.test', '/inbox');
  await pia.goto(`${base}/notifications`);
  check(await pia.getByText(/v1 waits for your approval/).isVisible(), 'Pia is told');
  await pia.goto(`${base}/requests`);
  const mine = pia.getByRole('region', { name: 'Waiting for your approval' });
  await mine.waitFor(); await shot(pia, '06-waiting');
  await phone(pia); await noScroll(pia, 'the Requests page'); await shot(pia, '07-waiting-phone'); await wide(pia);
  await mine.getByRole('link').click(); await pia.waitForURL(`**/documents/${lease}`);
  await press(pia, /^Approve v1/);
  await shot(pia, '08-approve');
  await phone(pia); await noScroll(pia, 'the Document page'); await shot(pia, '09-approve-phone'); await wide(pia);
  await pia.getByRole('button', { name: /^Approve v1/ }).last().click();
  await pia.getByText(/^Pia Lim: approved by Pia Lim/).waitFor();
  check(await pia.getByRole('button', { name: /^Approve v1/ }).count() === 0, 'hers is done');

  // 4. Demo takes the last step, and only then marks it Official.
  await demo.goto(page);
  check(await demo.getByRole('button', { name: /Official without approval/ }).count() > 0, 'until then it is only Official without approval');
  await shot(demo, '10-last-step');
  await press(demo, /^Approve v1/); await demo.getByRole('button', { name: /^Approve v1/ }).last().click();
  await demo.getByText(/^Approved, /).waitFor();
  check(sql(`SELECT state FROM version_states WHERE version_id = '${version(1)}'`) === 'draft', 'nothing is Official by itself');
  await shot(demo, '11-approved');
  check(await demo.getByRole('button', { name: 'Mark v1 Official' }).isVisible(), 'the top of the page asks for it');
  // And beside the approval that was just given.
  await press(demo, 'Mark Official, v1', 'Mark Official');
  await settle(demo);
  check(sql(`SELECT state || unapproved FROM version_states WHERE version_id = '${version(1)}'`) === 'officialfalse', 'approved, it is Official like any other');
  await jose.goto(`${base}/notifications`);
  check(await jose.getByText(/approved v1, the last step/).isVisible(), 'Jose is told that it was approved');

  // 5. The next one is rejected, with a reason.
  add(2);
  await jose.goto(page);
  await press(jose, /^Ask for approval/); await jose.getByRole('button', { name: 'Ask for approval', exact: true }).last().click();
  await jose.getByText('Pia Lim: their turn').waitFor();
  await pia.goto(page);
  await press(pia, /^Reject/);
  check(await pia.getByRole('button', { name: 'Reject v2', exact: true }).last().isDisabled(), 'rejecting takes a reason');
  await pia.getByLabel('Reason', { exact: true }).fill('Page 3 has no signature.');
  await shot(pia, '12-reject');
  await pia.getByRole('button', { name: /^Reject v2/ }).last().click();
  await pia.getByText('Reason: Page 3 has no signature.').first().waitFor();
  await jose.goto(page);
  check(await jose.getByText(/^Not approved: rejected by Pia Lim/).isVisible(), 'Jose reads who rejected it, and why');
  await shot(jose, '13-rejected');
  await phone(jose); await noScroll(jose, 'the Document page'); await shot(jose, '14-rejected-phone'); await wide(jose);

  // 6. It cannot wait, so Demo goes without approval.
  await demo.goto(page);
  await press(demo, /^Mark.*Official without approval/);
  await demo.getByLabel('Reason', { exact: true }).fill('The bidding closes today.');
  await shot(demo, '15-without');
  await demo.getByRole('button', { name: 'Mark Official', exact: true }).last().click();
  await demo.getByText('Not approved', { exact: true }).waitFor();
  check(sql(`SELECT state || unapproved FROM version_states WHERE version_id = '${version(2)}'`) === 'officialtrue', 'and the Version says so');
  await shot(demo, '16-not-approved');

  // 7. Vera, who only looks, reads that too, and of no approval.
  const vera = await signIn('vera@acme.test', '/inbox');
  await vera.goto(page);
  check(await vera.getByText(/It was made Official without the approval/).isVisible(), 'Vera reads that it was not approved');
  check(await vera.getByText(/Pia Lim|rejected|The bidding closes/).count() === 0, 'and not who rejected it, nor why');
  await phone(vera); await noScroll(vera, 'the Document page'); await shot(vera, '17-viewer-phone');

  await demo.goto(`${base}/activity`);
  check(await demo.getByText(/marked v2 Official, without approval/).first().isVisible(), 'the Activity log says it too');
  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
