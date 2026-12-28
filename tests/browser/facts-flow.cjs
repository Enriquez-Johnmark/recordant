const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of Facts (W14.12, D-222): someone records the monthly rent
// a lease says, then the new one of its amendment, and says that it changed;
// asks what it was on a day; corrects one, ends one and takes one back; sees
// what the records said before; records what the Document's type usually says
// (W14.13); and erases one that names a person. On a desktop and a phone.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes them.
// Usage: node tests/browser/facts-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-facts-'));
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
  const [lease, amendment] = [id('DC', 1), id('DC', 2)];
  sql(`INSERT INTO documents (company_id, id, title, status, folder_id, document_type_id, created_by, filed_by, filed_at)
       SELECT '${company}', x.id, x.title, 'filed', f.id, t.id, ${demo}, ${demo}, now()
       FROM (VALUES ('${lease}', 'Lease of Unit 3B'), ('${amendment}', 'Amendment 1, Lease of Unit 3B')) x (id, title),
         (SELECT id FROM folders WHERE company_id = '${company}' ORDER BY id LIMIT 1) f,
         (SELECT id FROM document_types WHERE company_id = '${company}' ORDER BY id LIMIT 1) t`);
  for (const [n, document] of [[1, lease], [2, amendment]]) {
    sql(`BEGIN; INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
           VALUES ('${company}', '${id('VR', n)}', (SELECT storage_folder || '/kF${n}' FROM companies WHERE id = '${company}'), repeat('${n}', 64), 10, 'application/pdf', 'scan.pdf');
         INSERT INTO versions (company_id, id, document_id, created_by) VALUES ('${company}', '${id('VR', n)}', '${document}', ${demo}); COMMIT`);
  }
  sql(`UPDATE version_states SET state = 'official' WHERE version_id = '${id('VR', 1)}'`);
  sql(`INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ('${company}', '${id('VR', 1)}', 'read', 12, 12)
       ON CONFLICT (company_id, version_id) DO UPDATE SET state = 'read', pages = 12, pages_done = 12`);
  sql(`INSERT INTO contacts (company_id, id, name, kind, created_by) VALUES ('${company}', '${id('CN', 1)}', 'Santos Realty and Property Management Corporation', 'organisation', ${demo})`);
  sql(`INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, created_by)
       SELECT '${company}', '${id('NK', 1)}', '${lease}', id, '${id('CN', 1)}', ${demo} FROM link_types WHERE company_id = '${company}' AND for_contacts ORDER BY id LIMIT 1`);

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
  const panel = p.getByRole('region', { name: 'Facts' });
  const says = async (text) => { await panel.getByText(text).first().waitFor(); };
  const choose = async (label, option) => { await p.getByLabel(label, { exact: true }).click(); await p.getByRole('option', { name: option, exact: true }).click(); };
  const record = async ({ name, kind = 'Text', value, from = '', until = '', page = '1' }) => {
    await p.getByLabel('What it is').fill(name);
    if (kind !== 'Text') await choose('Kind of value', kind);
    await p.getByLabel('What the Document says').fill(value);
    await p.getByLabel('First day (optional)').fill(from);
    await p.getByLabel('Last day (optional)').fill(until);
    await p.getByLabel(/^Page/).fill(page);
    await p.getByRole('button', { name: 'Record Fact' }).click();
  };

  // The rent the lease says. What it is about is there, as its one link.
  await p.goto(`${base}/documents/${lease}`);
  await panel.getByText('What this Document says of a Contact or a').waitFor();
  await panel.getByRole('button', { name: 'Record a Fact' }).click();
  check((await p.getByRole('textbox', { name: 'Contact' }).or(p.getByRole('combobox', { name: 'Contact', exact: true })).first().inputValue()).startsWith('Santos Realty'), 'a new Fact is about what the Document is linked to');
  await record({ name: '', kind: 'Amount', value: 'a lot', page: '13' });
  await p.getByText('Enter a page from 1 to 12.').waitFor();
  check(await p.getByLabel('What it is').evaluate((input) => input === globalThis.document.activeElement), 'the first thing to put right has the focus');
  await shot('1-refused');
  await record({ name: 'Monthly rent', value: '50,000', from: '2024-06-01', page: '3' });
  await p.getByText('Fact recorded.').waitFor();
  await says('PHP 50,000.00');
  await says('From Jun 1, 2024 · page 3 of v1');
  await shot('2-recorded');

  // The amendment says another, once one of its Versions is Official.
  await p.goto(`${base}/documents/${amendment}`);
  await says('mark a Version Official first');
  await p.getByRole('button', { name: 'Mark v1 Official' }).click();
  await p.getByRole('button', { name: 'Mark Official', exact: true }).click();
  await panel.getByRole('button', { name: 'Record a Fact' }).click();
  await p.locator('input[list]').fill('Santos Realty and Property Management Corporation');
  // The list came, and what was typed is on it.
  await p.locator('datalist option').first().waitFor({ state: 'attached' });
  await record({ name: 'Monthly rent', kind: 'Amount', value: '55000', from: '2025-06-01' });
  await p.getByText('It says already: PHP 50,000.00 from Jun 1, 2024.').waitFor();
  check(await p.getByRole('button', { name: 'Record Fact' }).isDisabled(), 'it waits for an answer');
  await shot('3-what-is-right');
  await p.getByRole('radio', { name: 'It changed' }).check();
  await p.getByRole('button', { name: 'Record Fact' }).click();
  await p.getByText('Fact recorded.').waitFor();
  await says('PHP 55,000.00');

  // Asked for a day.
  await panel.getByRole('link', { name: /^Santos Realty/ }).click();
  await p.getByRole('heading', { name: 'True today' }).waitFor();
  const main = p.getByRole('region', { name: /^True / });
  await main.getByText('PHP 55,000.00').waitFor();
  await p.getByText('Other days').click();
  await main.getByText('Jun 1, 2024 to May 31, 2025').waitFor();
  await shot('4-today');
  await p.getByLabel('True on').fill('2025-01-15');
  await p.getByRole('button', { name: 'Show' }).click();
  await p.getByRole('heading', { name: 'True on Jan 15, 2025' }).waitFor();
  check(new URL(p.url()).search === '?on=2025-01-15', 'the day is in the address');
  check((await main.locator('p').first().innerText()) === 'PHP 50,000.00', 'the rent of that day comes first');
  await main.getByRole('link', { name: 'Lease of Unit 3B' }).click();

  // The lease said something else, on page 4.
  await panel.getByRole('button', { name: /^Change Monthly rent/ }).click();
  await p.getByRole('radio', { name: 'It was recorded wrong' }).check();
  await p.getByLabel('What the Document says').fill('50500');
  await p.getByLabel(/^Page/).fill('4');
  await shot('5-correcting');
  await p.getByRole('button', { name: 'Correct Fact' }).click();
  await p.getByText('Fact corrected.').waitFor();
  await says('Jun 1, 2024 to May 31, 2025 · page 4 of v1');

  // One is ended, one is taken back, and one names a person.
  for (const fact of [{ name: 'Caretaker', value: 'Juan dela Cruz' }, { name: 'Parking slots', kind: 'Number', value: '2' }]) {
    await panel.getByRole('button', { name: 'Record a Fact' }).click();
    await record(fact);
    await says(fact.name);
    await p.getByLabel('What it is').waitFor({ state: 'detached' });
  }
  await panel.getByRole('button', { name: /^Change Caretaker/ }).click();
  await p.getByRole('radio', { name: 'It stopped being true' }).check();
  await p.getByRole('button', { name: 'Record last day' }).click();
  await p.getByText('Enter the last day it was true.').waitFor();
  await p.getByLabel('Last day it was true').fill('2025-12-31');
  await p.getByRole('button', { name: 'Record last day' }).click();
  await says('Until Dec 31, 2025');
  await panel.getByRole('button', { name: /^Change Parking slots/ }).click();
  await p.getByRole('radio', { name: 'It should not be here' }).check();
  await shot('6-taking-back');
  await p.getByRole('button', { name: 'Take back' }).click();
  await p.getByText('Fact taken back.').waitFor();
  check(!(await panel.innerText()).includes('Parking'), 'what was taken back is gone');

  // What it said before is there for an admin.
  await p.goto(`${base}/contacts/${id('CN', 1)}`);
  await p.getByRole('link', { name: 'Facts', exact: true }).click();
  await p.getByRole('heading', { name: 'True today' }).waitFor();
  for (const more of await p.locator('summary', { hasText: 'Other days' }).all()) {
    if (!(await more.evaluate((summary) => summary.parentElement.open))) await more.click();
  }
  await main.getByText(/^Corrected on /).first().waitFor();
  await main.getByText(/^Taken back on /).waitFor();
  await shot('7-history');
  await p.getByLabel('As recorded by (optional)').fill('2024-01-01');
  await p.getByRole('button', { name: 'Show' }).click();
  await p.getByText('Nothing was recorded by then.').waitFor();
  await p.getByRole('link', { name: 'Back to today' }).click();
  await p.getByRole('heading', { name: 'True today', exact: true }).waitFor();

  // The Version it came from is no longer Official: nothing changes, and it says so.
  sql(`UPDATE version_states SET state = 'withdrawn', reason = 'Signed copy pending' WHERE version_id = '${id('VR', 1)}'`);
  await p.reload();
  await p.getByText('Check again: its Version is no longer Official').first().waitFor();

  // A phone.
  await p.setViewportSize({ width: 390, height: 844 });
  await noScroll(p, 'the Facts page on a phone');
  await shot('8-phone');
  await p.goto(`${base}/documents/${amendment}`);
  await panel.getByRole('button', { name: 'Record a Fact' }).click();
  await noScroll(p, 'the form on a phone');
  await shot('9-phone-form');

  // What its type usually says is offered until it is recorded (W14.13): of
  // tenants there may be two, so nothing is asked about the first.
  sql(`INSERT INTO document_type_facts (company_id, id, type_id, name, kind, several)
       SELECT company_id, new_ulid(), document_type_id, x.name, x.kind, x.several
       FROM documents, (VALUES ('MONTHLY RENT', 'amount', false), ('Tenant', 'text', true), ('Last day to renew the lease', 'date', false)) x (name, kind, several)
       WHERE id = '${amendment}'`);
  await p.reload();
  const missing = panel.getByRole('list', { name: 'Usual for this type and not recorded yet:' });
  await missing.waitFor();
  check(!(await missing.innerText()).includes('MONTHLY RENT'), 'the rent is recorded already');
  await missing.getByRole('button', { name: 'Record Last day to renew the lease' }).click();
  check(await p.getByLabel('What the Document says').getAttribute('type') === 'date', 'its value is a day');
  await missing.getByRole('button', { name: 'Record Tenant' }).click();
  await p.waitForFunction(() => [...globalThis.document.querySelectorAll('input')].some((input) => input.value === 'Tenant'));
  await noScroll(p, 'what is offered on a phone');
  await shot('10-usual');
  await p.locator('input[list]').fill('Santos Realty and Property Management Corporation');
  await p.locator('datalist option').first().waitFor({ state: 'attached' });
  await p.getByLabel('What the Document says').fill('Lina Reyes');
  await p.getByRole('button', { name: 'Record Fact' }).click();
  await says('Lina Reyes');
  check(!(await missing.innerText()).includes('Tenant'), 'what was recorded is offered no more');
  await panel.getByRole('button', { name: 'Record another Fact' }).click();
  await p.locator('input[list]').fill('Santos Realty and Property Management Corporation');
  await p.locator('datalist option').first().waitFor({ state: 'attached' });
  await record({ name: 'Tenant', value: 'Marco Diaz' });
  await says('Marco Diaz');

  // The caretaker asks to be forgotten.
  await p.goto(`${base}/personal-data`);
  const find = async () => {
    await p.getByLabel('Name, email, phone or TIN').fill('Juan dela Cruz');
    await p.getByRole('button', { name: 'Find', exact: true }).click();
  };
  await find();
  await p.getByRole('heading', { name: /^Found 2 Facts and/ }).waitFor();
  await noScroll(p, 'the Personal data page on a phone');
  await panel.getByRole('button', { name: /^Erase the Fact/ }).first().click();
  await shot('11-erasing');
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await p.getByRole('button', { name: 'Erase Fact' }).click();
  await p.locator('#reentry-password').waitFor(); await p.fill('#reentry-password', password);
  await p.keyboard.press('Enter');
  await p.getByRole('heading', { name: /^Found 1 Fact and/ }).waitFor();
  await panel.getByRole('button', { name: /^Erase the Fact/ }).first().click();
  await p.getByRole('button', { name: 'Erase Fact' }).click();
  await p.waitForFunction(() => !globalThis.document.body.innerText.includes('Erase Fact'));
  check(sql(`SELECT count(*) FROM facts WHERE to_jsonb(facts)::text LIKE '%dela Cruz%'`) === '0', 'no Fact names him any more');
  check(sql(`SELECT count(*) FROM activity_payloads WHERE payload::text LIKE '%dela Cruz%'`) === '0', 'nor does the Activity log');

  await b.close();
  check(errs.length === 0, `no errors in the console${errs.length ? `: ${errs.join('; ')}` : ''}`);
})().catch(e => { console.error(e.stack || String(e)); process.exit(1); });
