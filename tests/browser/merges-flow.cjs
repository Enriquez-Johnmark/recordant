const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of merging duplicates (W14.13, D-225): the demo admin finds
// the same supplier twice, merges one into the other with the keyboard, and
// reads the Documents, the Projects and the Facts of both on one page, with
// what was recorded of the duplicate beside it; the duplicate's address leads
// there; undoes it, and each has its own again. The same for a Project, whose
// code another has when the merge is undone. On a desktop and a phone.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes them.
// Usage: node tests/browser/merges-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, reach, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-merges-'));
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
(async () => {
  const company = sql(`SELECT company_id FROM memberships m JOIN users u ON u.id = m.user_id WHERE u.email = 'demo@acme.test'`);
  const demo = sql(`SELECT id FROM users WHERE email = 'demo@acme.test'`);
  const id = (kind, n) => `01KC0000000000000000${kind}${String(n).padStart(4, '0')}`;
  sql(`INSERT INTO contacts (company_id, id, name, kind, supplier, tin, address, phone, created_by) VALUES
       ('${company}', '${id('CN', 1)}', 'Santos Realty and Property Management Corporation', 'organisation', true, '12345678900000', '3F Santos Bldg, Pasong Tamo, Makati', '02 8555 0100', ${demo}),
       ('${company}', '${id('CN', 2)}', 'SRPMC (Santos Realty)', 'organisation', true, '12345678900001', 'Unit 3, 2210 Chino Roces Ave, Makati City 1231', '0917 555 0101', ${demo})`);
  sql(`INSERT INTO projects (company_id, id, name, code, contact_id, starts_on, created_by) VALUES
       ('${company}', '${id('PJ', 1)}', 'Unit 3B fit-out', '2026-014', '${id('CN', 1)}', '2026-01-05', ${demo}),
       ('${company}', '${id('PJ', 2)}', '3B fitout', 'FO-3B', '${id('CN', 2)}', '2026-01-12', ${demo})`);
  for (const [n, title, contact, project, rent] of [[1, 'Lease of Unit 3B', 1, 1, 50000], [2, 'Lease of the parking slots', 2, 2, 7500]]) {
    sql(`INSERT INTO documents (company_id, id, title, status, folder_id, document_type_id, created_by, filed_by, filed_at)
         SELECT '${company}', '${id('DC', n)}', '${title}', 'filed', f.id, t.id, ${demo}, ${demo}, now()
         FROM (SELECT id FROM folders WHERE company_id = '${company}' ORDER BY id LIMIT 1) f,
              (SELECT id FROM document_types WHERE company_id = '${company}' ORDER BY id LIMIT 1) t`);
    sql(`BEGIN; INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
           VALUES ('${company}', '${id('VR', n)}', (SELECT storage_folder || '/kM${n}' FROM companies WHERE id = '${company}'), repeat('${n}', 64), 10, 'application/pdf', 'scan.pdf');
         INSERT INTO versions (company_id, id, document_id, created_by) VALUES ('${company}', '${id('VR', n)}', '${id('DC', n)}', ${demo}); COMMIT`);
    sql(`UPDATE version_states SET state = 'official' WHERE version_id = '${id('VR', n)}'`);
    sql(`INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, created_by)
         SELECT '${company}', '${id('NK', n)}', '${id('DC', n)}', id, '${id('CN', contact)}', ${demo} FROM link_types WHERE company_id = '${company}' AND for_contacts ORDER BY id LIMIT 1`);
    sql(`INSERT INTO document_links (company_id, id, document_id, type_id, project_id, created_by)
         SELECT '${company}', '${id('NP', n)}', '${id('DC', n)}', id, '${id('PJ', project)}', ${demo} FROM link_types WHERE company_id = '${company}' AND for_projects ORDER BY id LIMIT 1`);
    sql(`BEGIN; INSERT INTO facts (company_id, id, contact_id, name, kind, amount_value, currency, valid_from, recorded_by, source_version_id, source_page)
         VALUES ('${company}', '${id('FA', n)}', '${id('CN', contact)}', 'Monthly rent${n === 2 ? ', parking' : ''}', 'amount', ${rent}, 'PHP', '2026-01-01', ${demo}, '${id('VR', n)}', 1);
         INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by) VALUES ('${company}', '${id('FA', n)}', '${id('VR', n)}', 1, ${demo}); COMMIT`);
  }

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  const context = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
  const p = await context.newPage();
  p.on('pageerror', e => errs.push(e.message));
  p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
  await p.goto(`${base}/login`);
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', password);
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox');
  const shot = (name) => pictured(p, `${dir}/${name}.png`);
  const kept = `/contacts/${id('CN', 1)}`;
  const panel = p.getByRole('region', { name: 'Merged duplicates' });
  const focused = () => p.evaluate(() => document.activeElement?.textContent ?? '');

  // On the page of the one to keep, with the keyboard alone.
  await p.goto(`${base}${kept}`);
  await p.getByRole('heading', { name: 'Santos Realty and Property Management Corporation', level: 1 }).waitFor();
  check(await p.getByText('Lease of the parking slots').count() === 0, 'what is the duplicate’s is not here');
  check(await panel.count() === 0, 'with nothing merged there is no panel');
  await reach(p, p.getByRole('button', { name: 'Merge duplicate' }), 'Merge duplicate');
  await p.keyboard.press('Enter');
  const box = p.getByLabel('The duplicate Contact');
  await box.waitFor();
  await reach(p, p.getByRole('button', { name: 'Merge', exact: true }), 'Merge');
  await p.keyboard.press('Enter');
  await p.getByText('Choose the duplicate from the list.').waitFor();
  await p.waitForFunction(() => document.activeElement?.id.endsWith('-duplicate'));
  check(true, 'nothing chosen is refused, and focus goes there');
  await p.keyboard.type('SRP');
  await p.locator('datalist option').first().waitFor({ state: 'attached' });
  await p.keyboard.type('MC (Santos Realty)');
  await shot('1-form');
  await reach(p, p.getByRole('button', { name: 'Merge', exact: true }), 'Merge');
  await p.keyboard.press('Enter');
  await panel.getByText('SRPMC (Santos Realty)').waitFor();
  await panel.getByText('123-456-789-00001').waitFor();
  await p.getByText('Lease of the parking slots').first().waitFor();
  await p.getByRole('link', { name: '3B fitout' }).waitFor();
  await p.locator('#activity-entries').getByText('merged “SRPMC (Santos Realty)” into it, as a duplicate').waitFor();
  check(true, 'the page has the Documents, the Projects and what was recorded of both');
  await shot('2-merged');

  // Its own address leads there, and its Facts are the other’s too.
  await p.goto(`${base}/contacts/${id('CN', 2)}/facts`);
  await p.waitForURL(`**${kept}/facts`);
  await p.getByText('PHP 50,000.00').waitFor(); await p.getByText('PHP 7,500.00').waitFor();
  await shot('3-facts');
  await p.goto(`${base}/contacts?q=SRPMC`);
  await p.getByRole('link', { name: 'Santos Realty and Property Management Corporation' }).waitFor();
  check(await p.getByRole('link', { name: 'SRPMC (Santos Realty)' }).count() === 0, 'its name finds the one that was kept');

  // The Projects are twins as well.
  await p.goto(`${base}/projects/${id('PJ', 1)}`);
  await p.getByRole('button', { name: 'Merge duplicate' }).click();
  await p.getByLabel('The duplicate Project').fill('3B fitout');
  await p.locator('datalist option').first().waitFor({ state: 'attached' });
  await p.getByLabel('The duplicate Project').fill(await p.locator('datalist option').first().getAttribute('value'));
  await p.getByRole('button', { name: 'Merge', exact: true }).click();
  await panel.getByText('FO-3B').waitFor();
  await shot('4-project');
  sql(`UPDATE projects SET code = 'FO-3B' WHERE id = '${id('PJ', 1)}'`);
  await p.getByRole('button', { name: 'Undo the merge of 3B fitout' }).click();
  await p.getByText('“Unit 3B fit-out” has the code FO-3B now. Change that first, then undo the merge.').waitFor();
  await shot('5-code-taken');
  sql(`UPDATE projects SET code = '2026-014' WHERE id = '${id('PJ', 1)}'`);
  await p.getByRole('button', { name: 'Undo the merge of 3B fitout' }).click();
  await panel.waitFor({ state: 'detached' });

  // On a phone, then undone.
  await p.setViewportSize({ width: 390, height: 844 });
  await p.goto(`${base}${kept}`);
  await panel.waitFor();
  await noScroll(p, 'the page of one that others were merged into, on a phone');
  await shot('6-phone');
  await p.getByRole('button', { name: 'Merge duplicate' }).click();
  await box.waitFor();
  await noScroll(p, 'the form on a phone');
  await shot('7-phone-form');
  await p.getByRole('button', { name: 'Cancel' }).click();
  await p.getByRole('button', { name: 'Undo the merge of SRPMC (Santos Realty)' }).click();
  await panel.waitFor({ state: 'detached' });
  check((await focused()) === 'Santos Realty and Property Management Corporation', 'what was undone is gone, and focus goes to the name');
  check(await p.getByText('Lease of the parking slots').count() === 0, 'each has its own again');
  await p.goto(`${base}/contacts/${id('CN', 2)}`);
  await p.getByRole('heading', { name: 'SRPMC (Santos Realty)', level: 1 }).waitFor();
  await p.getByText('Lease of the parking slots').first().waitFor();
  await p.getByRole('link', { name: '3B fitout' }).waitFor();
  check(true, 'the duplicate is back with what is its own');

  await b.close();
  check(errs.length === 0, `no errors in the console${errs.length ? `: ${errs.join('; ')}` : ''}`);
})().catch(e => { console.error(e.stack || String(e)); process.exit(1); });
