const { chromium } = require('playwright');
const crypto = require('crypto');
// Browser check of saved filters (W2.12, D-160): Jose, Staff, opens the
// built-in "No Official version" from its button, narrows the list, saves
// it under a name, sees that nobody else has it, renames it, shares it after
// reading who will see what, puts another list in its place, and finds the
// rest under "More". Vera, a Viewer, uses the shared one, cannot change it,
// and sees only what she may open counted. Jose deletes it. Names already
// taken are explained, focus follows what opens, and a phone shows it all
// without scrolling sideways. Run by hand, like folder-list-flow.cjs (see
// README). Needs the web server on a fresh database with the demo seed; the
// check adds Jose, Vera, Finance and what is in it with `psql`.
// Usage: node tests/browser/saved-filters-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-filters-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const finance = '01KC00000000000000000FDM01';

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
  await p.getByRole('button', { name: 'Use an authenticator app instead' }).click();
  const secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
}

(async () => {
  for (const [name, email, role] of [['Jose Reyes', 'jose@acme.test', 'Staff'], ['Vera Cruz', 'vera@acme.test', 'Viewer']]) {
    sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
         SELECT '${name}', '${email}', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test' ON CONFLICT DO NOTHING`);
    sql(`INSERT INTO memberships (company_id, user_id, role_id)
         SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = '${role}'
         WHERE u.email = '${email}' ON CONFLICT DO NOTHING`);
  }
  sql(`INSERT INTO folders (company_id, id, name) VALUES ('${company}', '${finance}', 'Finance')`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRM1' || CASE name WHEN 'Staff' THEN 1 ELSE 2 END, '${finance}', id,
              CASE name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
       FROM roles WHERE company_id = '${company}' AND name IN ('Staff', 'Viewer')`);
  // Two leases that expire within 60 days, one of them kept on paper, and an invoice.
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id, reference, document_date, expiry_date, paper_original)
       SELECT '${company}', '01KC0000000000000000DCM' || d.n, d.title, u.id, 'filed', '${finance}', now(), t.id, d.reference, d.dated::date,
              (now() AT TIME ZONE 'Asia/Manila')::date + d.days, d.paper
       FROM users u, (VALUES
         ('101', 'contract', 'Lease of Unit 3B, ABC Realty', 'LC-2025-0007', '2026-12-01', 30, 'kept'),
         ('102', 'contract', 'Lease of the Cebu warehouse', 'LC-2025-0011', '2026-11-05', 45, NULL),
         ('103', 'purchase_invoice', 'Invoice, Cebu Paper Supply', 'CPS-88121', '2026-12-10', NULL, NULL))
         AS d (n, kind, title, reference, dated, days, paper)
       JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = d.kind
       WHERE u.email = 'demo@acme.test'`);
  for (const [n, state] of [['101', 'official'], ['102', null], ['103', null]]) {
    const id = `01KC000000000000000VRF${n}`.padEnd(26, '0').slice(0, 26);
    sql(`BEGIN;
      INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
        VALUES ('${company}', '${id}', 'k${n}', repeat('a', 64), 10, 'application/pdf', 'scan.pdf');
      INSERT INTO versions (company_id, id, document_id, created_by) SELECT '${company}', '${id}', '01KC0000000000000000DCM${n}', id FROM users WHERE email = 'demo@acme.test';
      ${state ? `UPDATE version_states SET state = '${state}' WHERE version_id = '${id}';` : ''} COMMIT`);
  }

  const b = await chromium.launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function page(width = 1440, height = 900) {
    const context = await b.newContext({ viewport: { width, height }, deviceScaleFactor: scale });
    const p = await context.newPage();
    p.setDefaultTimeout(10000);
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
    return p;
  }
  const shot = (p, name) => p.screenshot({ path: `${dir}/${name}.png`, fullPage: true });
  const open = async (p, query = '') => { await p.goto(`${base}/folders?folder=${finance}${query}`); await p.waitForLoadState('networkidle'); };
  const quick = p => p.getByRole('navigation', { name: 'Quick filters' });
  const pill = (p, name) => quick(p).getByRole('link', { name });
  const row = (p, name) => p.getByRole('region', { name: 'Saved filters' }).getByRole('listitem').filter({ hasText: name });
  const said = async (p, text) => { await p.locator('output').getByText(text).waitFor(); check(true, `the page says “${text}”`); };
  const focused = (p, what) => p.evaluate(() => document.activeElement?.textContent || document.activeElement?.id).then(now => check(now.includes(what), `focus is on “${what}”`));
  const sideways = p => p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);

  // 1. The built-in ones are there from the start, each with what it finds.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  await open(jose);
  for (const [name, count] of [['All', 3], ['No Official version', 2], ['Expiring in 60 days', 2], ['Paper original kept', 1]]) {
    check(await pill(jose, new RegExp(`^${name} ${count} Documents?$`)).count() === 1, `“${name}” finds ${count}`);
  }
  check(await pill(jose, /^All/).getAttribute('aria-current') === 'true', '“All” is the one open');
  check(await jose.getByRole('button', { name: 'Save this filter' }).count() === 0, 'with nothing chosen there is nothing to save');
  check(await jose.getByRole('button', { name: 'More', exact: true }).count() === 0, 'and no “More” before one is saved');
  await shot(jose, '01-built-in');
  await pill(jose, /^Expiring in 60 days/).click(); await jose.waitForURL('**expires_within=60**');
  await jose.getByText('2 Documents match').waitFor();
  check(await pill(jose, /^Expiring/).getAttribute('aria-current') === 'true', 'the one opened is marked');
  check(await jose.getByRole('button', { name: 'Remove filter: Expires in the next 60 days' }).isVisible(), 'and said in words');
  check(await jose.getByRole('button', { name: 'Save this filter' }).count() === 0, 'one that is saved already is not saved again');

  // 2. Narrowed, it can be saved; only Jose has it.
  await jose.getByRole('button', { name: 'More filters' }).click();
  await jose.getByLabel('Official version', { exact: true }).click(); await jose.getByRole('option', { name: 'None' }).click();
  await jose.getByRole('button', { name: 'Apply filters' }).click(); await jose.waitForURL('**official=no**');
  await jose.getByRole('button', { name: 'Save this filter' }).click();
  check(await jose.getByLabel('Name', { exact: true }).evaluate(e => e === document.activeElement), 'the name has focus');
  await jose.getByRole('button', { name: 'Save filter' }).click();
  await jose.getByRole('region', { name: 'Save this filter' }).getByRole('alert').waitFor();
  check(true, 'a filter without a name is refused');
  await jose.getByLabel('Name', { exact: true }).fill('Expiring, still a draft');
  await shot(jose, '02-save');
  await jose.getByRole('button', { name: 'Save filter' }).click();
  await said(jose, 'Filter saved. Only you can see it.');
  await pill(jose, /^Expiring, still a draft 1 Document$/).waitFor();
  check(await pill(jose, /^Expiring, still/).getAttribute('aria-current') === 'true', 'it is a button, with its count, and open');

  // 3. "More": renamed, then shared after reading who sees what.
  await jose.getByRole('button', { name: 'More', exact: true }).click();
  check(await row(jose, 'Expiring, still a draft').getByText('Only you can see it').isVisible(), 'it says who sees it');
  await jose.getByRole('button', { name: 'Rename Expiring, still a draft' }).click();
  await jose.getByLabel('Name', { exact: true }).fill('Renew and sign'); await jose.getByRole('button', { name: 'Save name' }).click();
  await row(jose, 'Renew and sign').waitFor();
  await jose.getByRole('button', { name: 'Share Renew and sign' }).click();
  check(await jose.getByText(/^Everyone in .* will see its name and what it looks for\./).isVisible(), 'before sharing, the page says who will see what');
  await focused(jose, 'Share with everyone');
  await shot(jose, '03-share');
  await jose.getByRole('button', { name: 'Share with everyone' }).click();
  await said(jose, 'Filter shared with everyone in the company.');
  check(await row(jose, 'Renew and sign').getByText('Shared with everyone').isVisible(), 'it says it is shared');
  await focused(jose, 'Rename');

  // 4. Vera uses it and cannot change it; the counts are hers.
  const vera = await page();
  await signIn(vera, 'vera@acme.test');
  await open(vera);
  await pill(vera, /^Renew and sign \(shared\) 1 Document$/).click(); await vera.waitForURL('**official=no**');
  await vera.getByText('1 Document matches').waitFor();
  await vera.getByRole('button', { name: 'More', exact: true }).click();
  check(await row(vera, 'Renew and sign').getByText('Shared by Jose Reyes').isVisible(), 'it says who shared it');
  check(await row(vera, 'Renew and sign').getByRole('button').count() === 0, 'and offers her nothing to change it with');
  await vera.goto(`${base}/folders?folder=${finance}&reference=LC-2025`); await vera.waitForLoadState('networkidle');
  await vera.getByRole('button', { name: 'Save this filter' }).click();
  await vera.getByLabel('Name', { exact: true }).fill('Leases by number'); await vera.getByRole('button', { name: 'Save filter' }).click();
  await said(vera, 'Filter saved. Only you can see it.');
  await open(jose);
  check(!(await jose.content()).includes('Leases by number'), 'nobody else has hers, in the page or its data');
  await vera.getByRole('button', { name: 'More', exact: true }).click();
  await vera.getByRole('button', { name: 'Rename Leases by number' }).click();
  await vera.getByLabel('Name', { exact: true }).fill('RENEW and sign'); await vera.getByRole('button', { name: 'Save name' }).click();
  await row(vera, 'RENEW and sign').waitFor();
  await vera.getByRole('button', { name: 'Share RENEW and sign' }).click(); await vera.getByRole('button', { name: 'Share with everyone' }).click();
  await vera.getByText('A shared filter already has this name.').waitFor();
  check(true, 'a name that is shared already is explained when sharing');
  await shot(vera, '04-name-taken');

  // 5. Another list in its place; three are buttons and the rest are under "More".
  await jose.goto(`${base}/folders?folder=${finance}&paper=kept&sort=title&direction=asc`); await jose.waitForLoadState('networkidle');
  await jose.getByRole('button', { name: 'Save this filter' }).click();
  await jose.getByLabel('Save as').click(); await jose.getByRole('option', { name: 'In place of “Renew and sign”' }).click();
  check(await jose.getByLabel('Name', { exact: true }).inputValue() === 'Renew and sign', 'its name is kept unless changed');
  check(await jose.getByText('It is shared, so it changes for everyone in the company.').isVisible(), 'and the page says it changes for everyone');
  await shot(jose, '05-replace');
  await jose.getByRole('button', { name: 'Save filter' }).click(); await said(jose, 'Filter changed.');
  check(await pill(jose, /^Renew and sign/).getAttribute('aria-current') === 'true', 'it now looks for this list');
  for (const word of ['Unit', 'Cebu', 'CPS']) {
    await jose.goto(`${base}/folders?folder=${finance}&reference=${word}`); await jose.waitForLoadState('networkidle');
    await jose.getByRole('button', { name: 'Save this filter' }).click();
    await jose.getByLabel('Name', { exact: true }).fill(`Reference ${word}, a rather long name to see how it is cut short`);
    await jose.getByRole('button', { name: 'Save filter' }).click(); await said(jose, 'Filter saved.');
  }
  await open(jose);
  check(await quick(jose).getByRole('link').count() === 7, 'all, three built in and three saved are buttons');
  await jose.getByRole('button', { name: 'More', exact: true }).click();
  check(await jose.getByRole('region', { name: 'Saved filters' }).getByRole('listitem').count() === 4, 'every saved one is under “More”');
  await shot(jose, '06-more');

  // 6. On a phone.
  const phone = await page(390, 844);
  await phone.context().addCookies(await jose.context().cookies());
  await open(phone);
  check(!(await sideways(phone)), 'the page does not scroll sideways on a phone');
  await shot(phone, '07-phone');
  await phone.getByRole('button', { name: 'More', exact: true }).click();
  await phone.getByRole('button', { name: 'Share Reference Unit' }).click();
  check(!(await sideways(phone)), 'nor with everything open');
  await shot(phone, '08-phone-more');

  // 7. Deleted, it goes for everyone.
  await jose.getByRole('button', { name: 'Delete Renew and sign' }).click();
  check(await jose.getByText('It goes for everyone in the company. No Document changes.').isVisible(), 'deleting a shared one says it goes for everyone');
  await jose.getByRole('button', { name: 'Delete filter' }).click(); await said(jose, 'Filter deleted.');
  check(await jose.evaluate(() => document.activeElement?.getAttribute('aria-label')) === 'Filters', 'focus is on the filters, not lost');
  await open(vera);
  check(await pill(vera, /^Renew and sign/).count() === 0, 'Vera no longer has it');

  console.log('page errors:', JSON.stringify(errs));
  check(errs.length === 0, 'no page errors');
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
