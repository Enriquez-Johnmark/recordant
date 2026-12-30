const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the Facts AI proposes (W14.14 to W14.16, D-263). A lease is
// filed as Official: what its type usually says is proposed on its page, with
// the page it stands on, and is no Fact until someone records it, with what
// they change. One is refused. Its amendment proposes the new rent for the
// same Contact and the last day of the old one. The Requests page lists what
// is left to check. The AI is a stand-in on this machine
// (scripts/ai-stand-in.py), and the text of the pages is put there by hand:
// tests/reading.rs has the reader read it.
// Needs the web server and the workers on a fresh database with the demo
// seed, as scripts/browser-flows.sh makes them.
// Usage: node tests/browser/ai-facts-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-ai-facts-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';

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

/** As the worker does when it has made pictures of the two pages of the lease. */
function made(version) {
  const content = fs.readFileSync(path.join(__dirname, '../files/findings/receipt.jpg'));
  const folder = sql(`SELECT storage_folder FROM companies WHERE id = '${company}'`);
  for (const page of [1, 2]) {
    const key = `${folder}/ai-facts-page-${page}`;
    execFileSync('python3', ['-c', `
import boto3, sys
boto3.client("s3", endpoint_url="http://127.0.0.1:9000", region_name="us-east-1", aws_access_key_id="dev-worker-derived", aws_secret_access_key="dev-worker-derived").put_object(
    Bucket="recordant-derived", Key=sys.argv[1], Body=sys.stdin.buffer.read())`, key], { input: content });
    sql(`INSERT INTO derived_files (company_id, id, version_id, kind, page, storage_key, sha256, size_bytes, media_type)
         VALUES ('${company}', new_ulid(), '${version}', 'preview', ${page}, '${key}', repeat('a', 64), ${content.length}, 'image/jpeg')`);
  }
  sql(`INSERT INTO previews (company_id, version_id, pages, ready) VALUES ('${company}', '${version}', 2, 2)`);
}

const lease = ['CONTRACT OF LEASE\nTenant: Santos Supply', 'Monthly rent: Php 50,000.00 from June 1, 2024\nPassword of the gate: Blue Lamp'];
const amendment = ['AMENDMENT NO. 1\nMonthly rent: Php 55,000.00 from January 1, 2026'];

(async () => {
  sql(`UPDATE companies SET ai = true WHERE id = '${company}'`);
  sql(`INSERT INTO contacts (company_id, id, name, kind, client, created_by)
       SELECT '${company}', '01KC0000000000000000C0NTA1', 'Santos Supply Incorporated', 'organisation', true, id FROM users WHERE email = 'demo@acme.test'`);
  sql(`INSERT INTO document_type_facts (company_id, id, type_id, name, kind)
       SELECT '${company}', new_ulid(), t.id, x.name, x.kind
       FROM document_types t, (VALUES ('Monthly rent', 'amount'), ('Tenant', 'text')) x (name, kind) WHERE t.company_id = '${company}' AND t.name = 'Contract / Agreement'`);
  const b = await launch();
  console.log('screenshots in', dir);
  const p = await (await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale })).newPage();
  const shot = (name) => pictured(p, `${dir}/${name}.png`);
  await p.goto(`${base}/login`);
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', password); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/setup'); await withTheApp(p);
  await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');

  // Send a file, put its text there, and file it as Official.
  async function official(file, pages, title) {
    await p.goto(`${base}/inbox`);
    await p.setInputFiles('[data-testid=upload-input]', path.join(__dirname, '../files/findings', file));
    await p.locator('li', { hasText: file }).getByText('Ready').waitFor({ timeout: 30000 });
    const version = sql(`SELECT version_id FROM original_files WHERE company_id = '${company}' AND filename = '${file}'`);
    const id = sql(`SELECT document_id FROM versions WHERE id = '${version}'`);
    sql(`INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ('${company}', '${version}', 'read', ${pages.length}, ${pages.length})
         ON CONFLICT (company_id, version_id) DO UPDATE SET state = 'read', pages = ${pages.length}, pages_done = ${pages.length}`);
    pages.forEach((body, at) => sql(`INSERT INTO page_texts (company_id, version_id, page, body, read_from) VALUES ('${company}', '${version}', ${at + 1}, '${body}', 'file')`));
    await p.fill('#title', title);
    await p.fill('#document_type', 'Contract / Agreement');
    await p.click('#folder'); await p.getByRole('option', { name: 'General', exact: true }).click();
    await p.click('button:has-text("File document")');
    await p.waitForFunction(() => !document.querySelector('form[aria-label^="File "]'));
    check(sql(`SELECT state FROM version_states WHERE version_id = '${version}'`) === 'official', `${title} is Official`);
    return id;
  }
  const held = () => sql(`SELECT coalesce(string_agg(concat_ws(' ', name, coalesce(text_value, amount_value::text), valid_from, valid_to - 1), '; ' ORDER BY valid_from), '') FROM facts WHERE held_until IS NULL`);
  const proposed = p.getByRole('region', { name: 'Proposed by AI' });

  // 1. What the lease says is proposed, and is no Fact yet.
  const first = await official('invoice.pdf', lease, 'Lease of Santos');
  sql(`INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, created_by)
       SELECT '${company}', new_ulid(), '${first}', t.id, '01KC0000000000000000C0NTA1', d.created_by
       FROM link_types t, documents d WHERE t.company_id = '${company}' AND t.name = 'About' AND d.id = '${first}'`);
  made(sql(`SELECT id FROM versions WHERE document_id = '${first}'`));
  await p.goto(`${base}/documents/${first}`);
  const rent = proposed.getByRole('listitem').filter({ hasText: 'Monthly rent' });
  await rent.getByText('PHP 50,000.00', { exact: true }).waitFor({ timeout: 30000 });
  await rent.getByText('From Jun 1, 2024', { exact: true }).waitFor();
  await rent.getByText('Monthly rent, Santos Supply Incorporated', { exact: true }).waitFor();
  check(await proposed.getByRole('listitem').count() === 2, 'the two things its type usually says, and nothing else on the pages');
  check(held() === '', 'none of them is a Fact');
  await shot('1-proposed');

  // 2. The page it stands on, then the form, and what was changed is recorded.
  await rent.getByRole('button', { name: 'Show page 2, for Monthly rent' }).click();
  await p.getByText(/^Page 2 of \d/).first().waitFor();
  await rent.getByRole('button', { name: 'Check and record Monthly rent, PHP 50,000.00' }).focus();
  await p.keyboard.press('Enter');
  const amount = rent.getByLabel('What the Document says');
  check(await amount.inputValue() === '50000.00' && await rent.getByLabel('Page, from 1 to 2').inputValue() === '2', 'the form has what is proposed');
  await amount.fill('50,500');
  await shot('2-checking');
  await rent.getByRole('button', { name: 'Record Fact' }).click();
  await rent.waitFor({ state: 'detached' });
  check(held() === 'Monthly rent 50500.00 2024-06-01', 'what the person made of it is the Fact');

  // 3. One is refused, and it says so in the log without its value.
  await p.goto(`${base}/requests`);
  await p.getByRole('listitem').filter({ hasText: 'Lease of Santos' }).getByText('1 Fact proposed by AI · Contract / Agreement').waitFor();
  await shot('3-requests');
  await p.getByRole('link', { name: 'Lease of Santos' }).click();
  await proposed.getByRole('button', { name: 'Refuse Tenant, Santos Supply' }).click();
  await proposed.waitFor({ state: 'detached' });
  await p.getByText('refused the Fact “Tenant” that AI proposed from page 1 of v1').first().waitFor();
  check(held() === 'Monthly rent 50500.00 2024-06-01', 'nothing was recorded of it');

  // 4. The amendment follows what it amends, with the right days.
  const second = await official('receipt.jpg', amendment, 'Amendment 1');
  sql(`INSERT INTO document_relations (company_id, id, kind, from_id, to_id, created_by)
       SELECT '${company}', new_ulid(), 'amends', id, '${first}', created_by FROM documents WHERE id = '${second}'`);
  await p.goto(`${base}/documents/${second}`);
  await rent.getByText('Now: PHP 50,500.00 (From Jun 1, 2024). That ends on Dec 31, 2025.', { exact: true }).waitFor({ timeout: 30000 });
  await p.setViewportSize({ width: 390, height: 844 });
  await rent.getByRole('button', { name: /^Check and record/ }).click();
  await rent.getByRole('radio', { checked: true }).waitFor();
  await noScroll(p, 'the form on a phone'); await shot('4-follows-phone');
  await p.setViewportSize({ width: 1440, height: 900 });
  await rent.getByRole('button', { name: 'Record Fact' }).click();
  await rent.waitFor({ state: 'detached' });
  check(held() === 'Monthly rent 50500.00 2024-06-01 2025-12-31; Monthly rent 55000.00 2026-01-01', 'the old rent ends the day before the new one');

  // 5. When nothing came of it, it says why, in Filipino too.
  sql(`UPDATE ai_readings SET state = 'failed', why = 'limit', found = NULL, whole = NULL WHERE feature = 'facts'`);
  await p.reload();
  await proposed.getByText('The company used all of its AI help for this month.', { exact: false }).waitFor();
  await proposed.getByRole('button', { name: 'Try again' }).waitFor();
  await p.goto(`${base}/account`);
  await p.getByRole('button', { name: 'Filipino' }).click();
  await p.locator('html[lang="fil"]').waitFor();
  await p.setViewportSize({ width: 390, height: 844 });
  await p.goto(`${base}/documents/${second}`);
  await p.getByRole('region', { name: 'Mungkahi ng AI' }).getByText('Nagamit na ng kumpanya', { exact: false }).waitFor();
  await noScroll(p, 'the page in Filipino on a phone'); await shot('5-filipino-phone');

  await b.close();
})().catch(error => { console.error(error); process.exit(1); });
