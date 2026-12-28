const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the Reports page (W10.7, D-232): the four reports as an
// admin sees them, at desktop and phone width; a CSV, with the password; and
// Vera, who cannot open the Folder and may take nothing away.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/reports-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-reports-'));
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
const permits = '01KC00000000000000000FDR01';
const supplier = '01KC00000000000000000CTR01';
const checklist = '01KC00000000000000000CHR01';

(async () => {
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Vera Cruz', 'vera@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Viewer'
       WHERE u.email = 'vera@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO folders (company_id, id, name, restricted) VALUES ('${company}', '${permits}', 'Permits', true)`);
  const by = `(SELECT id FROM users WHERE email = 'demo@acme.test')`;
  const today = `(now() AT TIME ZONE 'Asia/Manila')::date`;
  const type = key => `(SELECT id FROM document_types WHERE company_id = '${company}' AND preset_key = '${key}')`;
  for (const [n, title, days, official] of [[1, 'Building permit, Unit 3B', 12, true], [2, 'Fire safety permit', 0, false], [3, 'Mayor’s permit 2025', -40, true], [4, 'Sanitary permit', 75, true]]) {
    const [document, version] = [`01KC00000000000000000DCR0${n}`, `01KC00000000000000000VRR0${n}`];
    sql(`BEGIN; INSERT INTO documents (company_id, id, title, status, folder_id, document_type_id, reference, expiry_date, created_by, filed_by, filed_at)
         VALUES ('${company}', '${document}', '${title}', 'filed', '${permits}', ${type('permit_licence')}, 'P-20${n}', ${today} + ${days}, ${by}, ${by}, now());
         INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
         SELECT '${company}', '${version}', storage_folder || '/v${n}', repeat('${n}', 64), 10, 'application/pdf', 'permit.pdf' FROM companies WHERE id = '${company}';
         INSERT INTO versions (company_id, id, document_id, created_by) VALUES ('${company}', '${version}', '${document}', ${by}); COMMIT`);
    if (official) sql(`UPDATE version_states SET state = 'official' WHERE version_id = '${version}'`);
  }
  [[1, 'Scan of the lease.pdf', 0], [2, 'Receipts, November.pdf', 9], [3, 'Old drawings.pdf', 45]].forEach(([n, name, days]) => {
    const [document, upload] = [`01KC00000000000000000DWR0${n}`, `01KC00000000000000000PRR0${n}`];
    sql(`INSERT INTO documents (company_id, id, title, created_by) VALUES ('${company}', '${document}', '${name}', ${by})`);
    sql(`INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id, created_at)
         SELECT '${company}', '${upload}', ${by}, '${name}', 'application/pdf', 10, storage_folder || '/r${n}', 'u', 'clean', '${document}', now() - interval '${days} days' FROM companies WHERE id = '${company}'`);
  });
  sql(`INSERT INTO contacts (company_id, id, name, kind, supplier, created_by) VALUES ('${company}', '${supplier}', 'Ang Builders', 'organisation', true, ${by})`);
  sql(`INSERT INTO checklists (company_id, id, name, is_for, created_by) VALUES ('${company}', '${checklist}', 'Supplier', 'contact', ${by})`);
  for (const key of ['permit_licence', 'contract']) sql(`INSERT INTO checklist_types (company_id, checklist_id, document_type_id) VALUES ('${company}', '${checklist}', ${type(key)})`);
  sql(`INSERT INTO record_checklists (company_id, checklist_id, contact_id) VALUES ('${company}', '${checklist}', '${supplier}')`);
  sql(`INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, created_by)
       SELECT '${company}', '01KC00000000000000000NKR01', '01KC00000000000000000DCR03', id, '${supplier}', ${by} FROM link_types WHERE company_id = '${company}' AND name = 'About'`);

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

  const report = p => p.getByRole('region').filter({ has: p.getByRole('heading', { level: 2 }) }).first();
  const lines = async p => (await report(p).getByRole('listitem').allInnerTexts()).map(text => text.replace(/\s+/g, ' '));
  const tab = async (p, name, says) => {
    await p.getByRole('navigation', { name: 'Reports' }).getByRole('link', { name, exact: true }).click();
    await p.getByRole('heading', { level: 2, name: says }).waitFor();
  };

  // 1. By type.
  const demo = await signIn('demo@acme.test', '/inbox');
  await demo.getByRole('link', { name: 'Reports', exact: true }).click(); await demo.waitForURL('**/reports');
  const row = await demo.getByRole('row', { name: /Permit \/ Licence/ }).innerText();
  check(row.replace(/\s+/g, ' ') === 'Permit / Licence 4 1 1', `the permits are counted: 4, one without an Official Version, one expired (${row})`);
  await shot(demo, '01-types');
  await phone(demo); await noScroll(demo, 'the types'); await shot(demo, '02-types-phone'); await wide(demo);

  // 2. What expires.
  await tab(demo, 'Expiring', 'What expires');
  let found = await lines(demo);
  check(found.length === 2 && /^Fire safety permit Permit \/ Licence · Permits · P-202 No Official Version .* Today$/.test(found[0]) && /In 12 days$/.test(found[1]), `the nearest is first (${found.join(' | ')})`);
  await shot(demo, '03-expiring');
  await demo.getByLabel('Expires', { exact: true }).click();
  await demo.getByRole('option', { name: 'Already expired' }).click(); await demo.waitForURL('**when=passed');
  await report(demo).getByText('40 days ago').waitFor();
  check((await lines(demo)).length === 1, 'what has expired is a list of its own');
  await phone(demo); await noScroll(demo, 'what expires'); await shot(demo, '04-expired-phone'); await wide(demo);
  await demo.getByRole('link', { name: 'Mayor’s permit 2025' }).click(); await demo.waitForURL('**/documents/*');
  check(true, 'a line leads to its Document');

  // 3. What waits in the Inbox.
  await demo.goto(`${base}/reports?report=inbox`);
  found = await lines(demo);
  check(found.length === 3 && /^Old drawings\.pdf/.test(found[0]) && /45 days$/.test(found[0]) && /Since today$/.test(found[2]), `the oldest is first (${found.join(' | ')})`);
  const ages = (await report(demo).locator('dl > div').allInnerTexts()).map(text => text.replace(/\s+/g, ' '));
  check(ages.join(', ') === 'Today 1, 1 to 7 days 0, 8 to 30 days 1, Longer 1', `with how many by age (${ages.join(', ')})`);
  await shot(demo, '05-inbox');
  await phone(demo); await noScroll(demo, 'the Inbox report'); await shot(demo, '06-inbox-phone'); await wide(demo);

  // 4. What is missing.
  await tab(demo, 'Missing', 'Missing Documents');
  found = await lines(demo);
  check(found.length === 1 && found[0] === 'Ang Builders Contact · Supplier Missing: Contract / Agreement Expired: Permit / Licence 0 of 2 there', `what a checklist misses is named (${found.join(' | ')})`);
  await shot(demo, '07-missing');
  await phone(demo); await noScroll(demo, 'the missing Documents'); await shot(demo, '08-missing-phone'); await wide(demo);

  // 5. One as a CSV: the password first.
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await demo.getByRole('button', { name: 'Export as CSV' }).click();
  await demo.getByRole('dialog').waitFor();
  const saved = demo.waitForEvent('download');
  await demo.fill('#reentry-password', password); await demo.keyboard.press('Enter');
  const file = await saved;
  const csv = fs.readFileSync(await file.path(), 'utf8');
  check(/^recordant-report-missing-\d{4}-\d\d-\d\d\.csv$/.test(file.suggestedFilename()) && /"As of \(Asia\/Manila\)"\r\n"Contact","Ang Builders","Supplier","Contract \/ Agreement","Permit \/ Licence",".* \+08:00"\r\n$/.test(csv), 'the file holds the line, with the zone');
  await demo.getByText('Exported. The Activity log keeps a record of this export.').waitFor();
  await shot(demo, '09-exported');
  await demo.goto(`${base}/activity`);
  check(await demo.getByText('downloaded the report on missing Documents').first().isVisible(), 'the Activity log says which one was taken');

  // 6. Vera cannot open the Folder, and takes nothing away.
  const vera = await signIn('vera@acme.test', '/inbox');
  await vera.goto(`${base}/reports`);
  check(await vera.getByText('No Documents are filed yet.').isVisible() && !(await vera.content()).includes('Permit / Licence'), 'she is told of no type she sees nothing of');
  await tab(vera, 'Missing', 'Missing Documents');
  check(/Missing: Contract \/ Agreement, Permit \/ Licence/.test((await lines(vera))[0]), 'what she cannot open is missing for her, and nothing says why');
  check(await vera.getByRole('button', { name: 'Export as CSV' }).count() === 0, 'and there is no export for her');
  await shot(vera, '10-viewer');
  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
