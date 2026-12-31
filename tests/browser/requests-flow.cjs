const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of document requests and checklists (W10.3, D-231): Demo keeps
// a checklist and gives it to a Project, sees what is missing and asks Jose
// for it; he attaches it from his Requests page and she is told. Vera, who
// only looks, reads how the checklist stands and of no request.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/requests-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-requests-'));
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
const finance = '01KC00000000000000000FDQ01';
const fitout = '01KC00000000000000000PRQ01';

(async () => {
  for (const [name, email, role] of [['Jose Reyes', 'jose@acme.test', 'Staff'], ['Vera Cruz', 'vera@acme.test', 'Viewer']]) {
    sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
         SELECT '${name}', '${email}', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test' ON CONFLICT DO NOTHING`);
    sql(`INSERT INTO memberships (company_id, user_id, role_id)
         SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = '${role}'
         WHERE u.email = '${email}' ON CONFLICT DO NOTHING`);
  }
  sql(`INSERT INTO folders (company_id, id, name, restricted) VALUES ('${company}', '${finance}', 'Permits', true)`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
       SELECT '${company}', '01KC00000000000000000GRQ01', '${finance}', id, 'contribute' FROM users WHERE email = 'jose@acme.test'`);
  sql(`INSERT INTO projects (company_id, id, name, code, status, created_by)
       SELECT '${company}', '${fitout}', 'Unit 3B fit-out', 'FO-26', 'active', id FROM users WHERE email = 'demo@acme.test'`);
  sql(`UPDATE document_types SET default_file_as = 'official' WHERE company_id = '${company}' AND preset_key = 'permit_licence'`);

  const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-files-'));
  const permit = path.join(files, 'Building permit 2027.pdf');
  fs.writeFileSync(permit, Buffer.concat([Buffer.from('%PDF-1.7\n', 'latin1'), Buffer.alloc(20000, 'permit')]));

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

  const choose = async (p, within, label, option) => {
    await within.getByLabel(label).click();
    await p.getByRole('option', { name: option, exact: true }).click();
    await p.getByRole('listbox').waitFor({ state: 'hidden' });
  };
  const list = p => p.getByRole('region', { name: /^Checklist/ });
  const requests = p => p.getByRole('region', { name: 'Requests' });
  const line = (p, text) => p.getByRole('listitem').filter({ hasText: text });

  // 1. A checklist, kept on the page beside the Document types.
  const demo = await signIn('demo@acme.test', '/inbox');
  await demo.goto(`${base}/document-types`);
  await demo.getByRole('link', { name: 'Checklists', exact: true }).click(); await demo.waitForURL('**/checklists');
  check(await demo.getByText('No checklists yet.').isVisible(), 'there is none at first');
  await shot(demo, '01-none');
  await demo.getByRole('button', { name: 'New checklist' }).click();
  const form = demo.getByRole('region', { name: 'New checklist' });
  await form.getByRole('button', { name: 'Add checklist' }).click();
  await form.getByText('Enter a name.').waitFor();
  check(await form.getByText('Choose at least one Document type.').isVisible(), 'what is missing is said');
  await form.getByLabel('Name', { exact: true }).fill('Fit-out');
  await form.getByLabel('One of your Projects').check();
  for (const type of ['Permit / Licence', 'Contract / Agreement']) await form.getByLabel(type, { exact: true }).check();
  await shot(demo, '02-new');
  await phone(demo); await noScroll(demo, 'the new checklist'); await shot(demo, '03-new-phone'); await wide(demo);
  await form.getByRole('button', { name: 'Add checklist' }).click();
  await demo.getByText('Checklist added.').waitFor();
  check(await line(demo, 'Fit-out').getByText('Contract / Agreement, Permit / Licence').isVisible(), 'it is on the page, with its types');
  await shot(demo, '04-added');

  // 2. The Project gets it, and shows what is missing.
  await demo.goto(`${base}/projects/${fitout}`);
  await list(demo).getByRole('button', { name: 'Choose a checklist' }).click();
  await choose(demo, demo.getByRole('region', { name: 'Choose a checklist' }), 'Checklist', 'Fit-out');
  await demo.getByRole('button', { name: 'Save checklist' }).click();
  await list(demo).getByText(/^0 of 2 there\./).waitFor();
  check(await list(demo).getByText('Missing', { exact: true }).count() === 2, 'both types are missing');

  // 3. She asks Jose for the permit.
  await list(demo).getByRole('button', { name: 'Ask for it (Permit / Licence)' }).click();
  const asking = demo.getByRole('region', { name: 'Ask for a Document' });
  check((await asking.getByLabel('Document type').textContent()).includes('Permit / Licence'), 'the form starts with the type that is missing');
  await asking.getByLabel('Who to ask').click();
  check(await demo.getByRole('option').count() === 2, 'only people who can file are offered');
  await demo.getByRole('option', { name: 'Jose Reyes' }).click(); await demo.getByRole('listbox').waitFor({ state: 'hidden' });
  await asking.getByLabel('What is needed (optional)').fill('The building permit, stamped by the city');
  await asking.getByLabel('Needed by (optional)').fill('2099-01-31');
  await shot(demo, '05-ask');
  await phone(demo); await noScroll(demo, 'the form to ask'); await shot(demo, '06-ask-phone'); await wide(demo);
  await asking.getByRole('button', { name: 'Send request' }).click();
  await requests(demo).getByText('Permit / Licence · The building permit, stamped by the city', { exact: true }).waitFor();
  check(await requests(demo).getByText('Asked of Jose Reyes by Demo User · Needed by Jan 31, 2099').isVisible(), 'the page says who is asked, and by when');
  check(await list(demo).getByText('Asked of Jose Reyes').isVisible(), 'and so does the checklist');
  await shot(demo, '07-asked');

  // 4. Jose is told, and attaches it from his Requests page.
  const jose = await signIn('jose@acme.test', '/inbox');
  await jose.goto(`${base}/notifications`);
  check(await jose.getByText(/^Demo User asks you for it, for Unit 3B fit-out, /).isVisible(), 'Jose is told');
  await shot(jose, '08-told');
  await jose.getByRole('link', { name: 'The building permit, stamped by the city' }).click(); await jose.waitForURL('**/requests');
  await shot(jose, '09-requests');
  await phone(jose); await noScroll(jose, 'the Requests page'); await shot(jose, '10-requests-phone'); await wide(jose);
  await jose.getByRole('link', { name: /^Attach it/ }).click(); await jose.waitForURL(`**/projects/${fitout}?request=*`);
  const attaching = jose.getByRole('region', { name: 'Attach a file' });
  check(await attaching.getByText('For the request: Permit / Licence · The building permit, stamped by the city').isVisible(), 'the form is open, for that request');
  check(await attaching.getByLabel('Document type').isDisabled(), 'with the type that was asked for');
  await attaching.getByLabel('File', { exact: true }).setInputFiles(permit);
  await choose(jose, attaching, 'How it belongs', 'Permit or licence of');
  if (!(await attaching.getByLabel('Folder', { exact: true }).textContent()).includes('Permits')) await choose(jose, attaching, 'Folder', 'Permits');
  await shot(jose, '11-attach');
  await attaching.getByRole('button', { name: 'Attach', exact: true }).click();
  await jose.getByText('Building permit 2027.pdf was filed.').waitFor({ timeout: 30000 });
  await list(jose).getByText(/^1 of 2 there\./).waitFor();
  check(await requests(jose).getByText('Nobody is asked for a Document.').isVisible(), 'the request is done, and the checklist has it');
  await shot(jose, '12-filed');

  // 5. Demo is told which Document it is.
  await demo.goto(`${base}/notifications`);
  check(await demo.getByText(/^Jose Reyes filed what you asked for, for Unit 3B fit-out, /).isVisible(), 'she is told that it was filed');
  await demo.goto(`${base}/requests`);
  check(await demo.getByRole('link', { name: 'Building permit 2027.pdf' }).isVisible(), 'and which Document it is');
  await shot(demo, '13-done');

  // 6. One she thinks better of.
  await demo.goto(`${base}/projects/${fitout}`);
  await requests(demo).getByRole('button', { name: 'Ask for a Document' }).click();
  await choose(demo, asking, 'Document type', 'Contract / Agreement'); await choose(demo, asking, 'Who to ask', 'Jose Reyes');
  await asking.getByRole('button', { name: 'Send request' }).click();
  await requests(demo).getByRole('button', { name: 'Cancel request (Contract / Agreement)' }).click();
  await requests(demo).getByText('Nobody is asked for a Document.').waitFor();
  check(true, 'cancelled, it is gone from the page');
  await jose.goto(`${base}/requests`);
  check(await jose.getByText('Nobody asks you for a Document.').isVisible(), 'and from his');

  // 7. Vera only looks, and cannot open the Folder.
  const vera = await signIn('vera@acme.test', '/inbox');
  await vera.goto(`${base}/projects/${fitout}`);
  await list(vera).getByText(/^0 of 2 there\./).waitFor();
  check(await requests(vera).count() === 0 && !(await vera.content()).includes('Building permit 2027'), 'her page counts what she can open, and says nothing of another');
  check(await list(vera).getByRole('button').count() === 0, 'and she changes nothing');
  await phone(vera); await noScroll(vera, 'the Project page'); await shot(vera, '14-viewer-phone');

  await demo.goto(`${base}/activity`);
  check(await demo.getByText('asked Jose Reyes for its “Permit / Licence”, needed by Jan 31, 2099').first().isVisible() && !(await demo.content()).includes('stamped by the city'), 'the Activity log says who was asked for what, and not in which words');
  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
