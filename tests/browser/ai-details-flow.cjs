const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the details AI proposes (W14.2, D-262). An invoice is sent
// to the Inbox; AI is asked to read it with the button, says what it found and
// on which page, and nothing of it is in the form until it is taken, one by
// one. The supplier's Contact is linked. What is filed is what was in the
// form. A file without text is not offered it. The AI is a stand-in on this
// machine (scripts/ai-stand-in.py), and the text of the pages is put there by
// hand: tests/reading.rs has the reader read it.
// Needs the web server and the workers on a fresh database with the demo
// seed, as scripts/browser-flows.sh makes them.
// Usage: node tests/browser/ai-details-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-ai-details-'));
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

const pages = [
  'Santos Supply, Inc.\nVAT Reg. TIN 123-456-789-000\nSALES INVOICE No. SI-0045\nDate: March 5, 2026',
  'Total Amount Due\nPhp 12,345.50',
];

(async () => {
  sql(`UPDATE companies SET ai = true WHERE id = '${company}'`);
  sql(`INSERT INTO contacts (company_id, id, name, kind, supplier, tin, created_by)
       SELECT '${company}', '01KC0000000000000000C0NTA1', 'Santos Supply Incorporated', 'organisation', true, '123456789', id FROM users WHERE email = 'demo@acme.test'`);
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

  // 1. Not offered before there is text, and then with a button.
  await p.setInputFiles('[data-testid=upload-input]', path.join(__dirname, '../files/findings/invoice.pdf'));
  await p.locator('li', { hasText: 'invoice.pdf' }).getByText('Ready').waitFor({ timeout: 30000 });
  await p.getByLabel('Reference no.').waitFor();
  const version = sql(`SELECT version_id FROM original_files WHERE company_id = '${company}' AND filename = 'invoice.pdf'`);
  const id = sql(`SELECT document_id FROM versions WHERE id = '${version}'`);
  const ai = p.getByRole('region', { name: 'Details read by AI' });
  check(await ai.count() === 0, 'there is nothing to send yet, so nothing is offered');
  sql(`INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ('${company}', '${version}', 'read', 2, 2)
       ON CONFLICT (company_id, version_id) DO UPDATE SET state = 'read', pages = 2, pages_done = 2`);
  pages.forEach((body, at) => sql(`INSERT INTO page_texts (company_id, version_id, page, body, read_from) VALUES ('${company}', '${version}', ${at + 1}, '${body}', 'file')`));
  await p.reload();
  await ai.getByText('The text of its pages is sent to the AI. You check what it finds.').waitFor();
  await shot('1-asked');
  await ai.getByRole('button', { name: 'Read the details with AI' }).focus();
  await p.keyboard.press('Enter');

  // 2. What it found, with its page, and none of it in the form.
  const found = ai.getByRole('list', { name: 'What AI read' });
  await found.waitFor({ timeout: 30000 });
  for (const said of ['Document date · page 1', 'Mar 5, 2026', 'Amount · page 2', 'PHP 12,345.50', 'Reference no. · page 1', 'SI-0045', 'Supplier · page 1', 'Santos Supply, Inc.', 'TIN of the supplier · page 1', '123-456-789-00000', 'In your Contacts', 'Santos Supply Incorporated']) {
    await found.getByText(said, { exact: true }).waitFor();
  }
  const form = async () => [await p.inputValue('#document_date'), await p.inputValue('#amount'), await p.inputValue('#reference')].join('|');
  check(await form() === '||', 'nothing fills itself in');
  check(sql(`SELECT concat_ws('|', document_date, amount, reference) FROM documents WHERE id = '${id}'`) === '', 'and nothing is saved');
  await shot('2-found');

  // 3. Each is taken by the person, one by one.
  await found.getByRole('button', { name: 'Use this: Document date' }).click();
  await found.getByRole('button', { name: 'Use this: Amount' }).click();
  check(await form() === '2026-03-05|12345.50|', 'only what was taken is in the form');
  check(await found.getByText('In the form').count() === 2, 'and it says which');
  await p.fill('#reference', 'SI-45');
  check(await found.getByRole('button', { name: 'Use this: Reference no.' }).isEnabled(), 'one can type something else');
  check(await found.getByRole('button', { name: 'Use this: TIN of the supplier' }).count() === 0, 'no type is chosen, so no field is there for the TIN');
  await p.fill('#document_type', 'Invoice (purchase)');
  await found.getByRole('button', { name: 'Use this: TIN of the supplier' }).click();
  check(await p.getByLabel('Supplier TIN').inputValue() === '123-456-789-00000', 'an invoice has one');
  await found.getByRole('button', { name: 'Link to Santos Supply Incorporated' }).click();
  await found.getByText('Choose below how the Document belongs to it.').waitFor();
  const link = p.getByRole('group', { name: 'Link 1' });
  check(await link.getByLabel('Contact', { exact: true }).inputValue() === 'Santos Supply Incorporated', 'the Contact is in the form');
  await link.getByRole('combobox', { name: 'How it belongs' }).click();
  await p.getByRole('option').first().click();
  await p.getByRole('listbox').waitFor({ state: 'detached' });
  await shot('3-taken');
  await p.setViewportSize({ width: 390, height: 844 });
  // A phone shows the list, and then the item one opens.
  await p.locator('li', { hasText: 'invoice.pdf' }).getByRole('link').first().click();
  await ai.scrollIntoViewIfNeeded(); await noScroll(p, 'what AI found on a phone'); await shot('4-phone');
  await p.setViewportSize({ width: 1440, height: 900 });

  // 4. Filed with what is in the form, and the proposals are gone.
  await p.click('#folder'); await p.getByRole('option', { name: 'General', exact: true }).click();
  await p.click('button:has-text("File document")');
  await p.waitForFunction(() => !document.querySelector('form[aria-label^="File "]'));
  check(sql(`SELECT concat_ws('|', status, document_date, amount, currency, reference) FROM documents WHERE id = '${id}'`) === 'filed|2026-03-05|12345.50|PHP|SI-45', 'it is filed with what was in the form');
  check(sql(`SELECT count(*) FROM document_links WHERE document_id = '${id}'`) === '1', 'and linked to the Contact');
  check(sql('SELECT count(*) FROM ai_readings') === '0', 'what was proposed is gone');
  await p.goto(`${base}/ai-help`);
  await p.getByRole('row', { name: / Details 1 US\$0\.\d\d$/ }).waitFor();
  check(true, 'and it is counted');

  // 5. When nothing came of it, it says so and why, in Filipino too.
  await p.goto(`${base}/inbox`);
  await p.setInputFiles('[data-testid=upload-input]', path.join(__dirname, '../files/findings/receipt.jpg'));
  await p.locator('li', { hasText: 'receipt.jpg' }).getByText('Ready').waitFor({ timeout: 30000 });
  sql(`INSERT INTO ai_readings (company_id, version_id, feature, state, why, asked_by)
       SELECT v.company_id, v.id, 'details', 'failed', 'limit', v.created_by FROM versions v JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
       WHERE v.company_id = '${company}' AND d.status = 'inbox'`);
  await p.reload();
  await ai.getByText('The company used all of its AI help for this month.', { exact: false }).waitFor();
  await ai.getByRole('button', { name: 'Try again' }).click();
  await ai.getByText('AI cannot read this file now.').waitFor();
  await shot('5-limit');
  await p.goto(`${base}/account`);
  await p.getByRole('button', { name: 'Filipino' }).click();
  await p.locator('html[lang="fil"]').waitFor();
  await p.goto(`${base}/inbox`);
  await p.setViewportSize({ width: 390, height: 844 });
  await p.locator('li', { hasText: 'receipt.jpg' }).getByRole('link').first().click();
  await p.getByRole('region', { name: 'Mga detalyeng binasa ng AI' }).getByText('Nagamit na ng kumpanya', { exact: false }).waitFor();
  await noScroll(p, 'the page in Filipino on a phone'); await shot('6-filipino-phone');

  await b.close();
})().catch(error => { console.error(error); process.exit(1); });
