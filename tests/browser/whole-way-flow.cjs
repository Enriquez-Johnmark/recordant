const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// The Stage 3 check (W3.10): a PDF, a phone photo and an Office file go the
// whole way, with the real virus scanner and the real tools. Each is checked,
// is shown in the Inbox, is filed and is shown on its Document; the photo is
// then found by words in it. The test virus of all scanners is refused in the
// same run, and the Activity log holds these steps and no others. Runs only
// with REAL_TOOLS=1 (scripts/browser-flows.sh), which starts the workers that
// draw and read pages too.
// Usage: node tests/browser/whole-way-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-shots-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const samples = path.join(__dirname, '..', 'files');
const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-files-'));

function totp(secret, t = Date.now()) {
  const bits = [...secret.replace(/=+$/, '')].map((c) => 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'.indexOf(c).toString(2).padStart(5, '0')).join('');
  const key = Buffer.from(bits.match(/.{8}/g).map((byte) => parseInt(byte, 2)));
  const counter = Buffer.alloc(8); counter.writeBigUInt64BE(BigInt(Math.floor(t / 1000 / 30)));
  const h = crypto.createHmac('sha1', key).update(counter).digest();
  const o = h[h.length - 1] & 0xf;
  return String(((h.readUInt32BE(o) & 0x7fffffff) % 1e6)).padStart(6, '0');
}
function check(ok, what) { if (!ok) throw new Error(`failed: ${what}`); console.log(`ok: ${what}`); }
function sql(query) { return execFileSync('psql', [db, '-v', 'ON_ERROR_STOP=1', '-At', '-c', query]).toString().trim(); }

/** What the demo company's Activity log gained since entry `after`, oldest first: what was done, and to which file. */
function logged(after) {
  return sql(`SELECT l.action || ' ' || coalesce(d.title, p.payload ->> 'filename', '')
              FROM activity_log l
              LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
              LEFT JOIN versions v ON v.company_id = l.company_id AND v.id = l.subject_id
              LEFT JOIN documents d ON d.company_id = l.company_id AND d.id = coalesce(v.document_id, l.subject_id)
              WHERE l.id > '${after}' ORDER BY l.id`).split('\n');
}

// In two pieces, or this file would be a virus to a scanner.
const virus = ['X5O!P%@AP[4\\PZX54(P^)7CC)7}$', 'EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*'].join('');
const sent = [
  { name: 'Delivery receipts.pdf', from: 'splitting/batch.pdf', type: 'Supporting Document', title: 'Delivery receipts of March', pages: 20 },
  { name: 'IMG_2041.jpg', from: 'reading/invoice-photo.jpg', type: 'Invoice (purchase)', title: 'Santos Hardware 004512', pages: 1 },
  { name: 'Demand letter.docx', from: 'formats/letter.docx', type: 'Correspondence', title: 'Demand letter to Dela Cruz', pages: 1 },
];

(async () => {
  const b = await launch();
  console.log('screenshots in', dir);
  const p = await b.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
  const shot = async (name) => { await p.waitForLoadState('networkidle'); await pictured(p, `${dir}/${name}.png`, { fullPage: false }); };
  await p.goto(`${base}/login`);
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', 'correct horse battery');
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
  const before = sql('SELECT coalesce(max(id), \'\') FROM activity_log');

  // 1. All four at once, as someone drops them on the page.
  for (const { name, from } of sent) fs.copyFileSync(path.join(samples, from), path.join(files, name));
  fs.writeFileSync(path.join(files, 'Statement.pdf'), virus);
  await p.setInputFiles('[data-testid=upload-input]', [...sent.map(({ name }) => name), 'Statement.pdf'].map((name) => path.join(files, name)));
  const item = (name) => p.locator('ul[aria-label="Inbox items"] li', { hasText: name });
  for (const { name } of sent) await item(name).getByText('Ready').waitFor({ timeout: 90000 });
  await item('Statement.pdf').getByText('A virus was found in this file').waitFor({ timeout: 90000 });
  check(await item('Statement.pdf').getByRole('link').count() === 0, 'the test virus is refused, and nobody can file it');
  check(sql(`SELECT count(*) FROM documents WHERE title = 'Statement.pdf'`) === '0', 'and it never became a Document');
  await shot('inbox');

  // 2. Each is shown, then filed, then shown on its Document.
  const shown = async (name, page = 1) => {
    const picture = p.getByAltText(`Page ${page} of ${name}`);
    await picture.waitFor({ timeout: 120000 });
    await picture.evaluate((image) => image.decode());
    check(await picture.evaluate((image) => image.naturalWidth > 500), `page ${page} of ${name} is shown`);
  };
  for (const [i, { name, type, title, pages }] of sent.entries()) {
    await p.goto(`${base}/inbox`); await item(name).getByRole('link').click();
    await p.locator(`form[aria-label="File ${name}"]`).waitFor();
    await shown(name);
    if (i === 0) {
      await p.getByText('This looks like 5 Documents in one scan').waitFor({ timeout: 120000 });
      console.log('ok: the sheets in the scan are found');
    }
    await shot(`inbox-${i + 1}`);
    await p.fill('#document_type', type); await p.fill('#title', title);
    await p.click('#folder'); await p.getByRole('option', { name: 'General', exact: true }).click();
    await p.click('button:has-text("File document")');
    await p.locator(`form[aria-label="File ${name}"]`).waitFor({ state: 'detached' });
    const id = sql(`SELECT id FROM documents WHERE title = '${title}' AND status = 'filed'`);
    await p.goto(`${base}/documents/${id}`);
    await shown(name);
    if (pages > 1) { await p.getByRole('button', { name: 'Next page' }).click(); await shown(name, 2); }
    await shot(`document-${i + 1}`);
  }

  // 3. The photo is found by what is written on the paper.
  const words = async () => sql(`SELECT count(*) FROM page_texts WHERE body LIKE '%Portland%'`) !== '0';
  for (let tries = 0; !(await words()) && tries < 120; tries += 1) await p.waitForTimeout(1000);
  await p.goto(`${base}/search`);
  await p.getByRole('searchbox').fill('Portland cement'); await p.keyboard.press('Enter');
  await p.getByRole('link', { name: 'Santos Hardware 004512' }).waitFor({ timeout: 15000 });
  await shot('found');

  // 4. What the log says is what was done.
  const steps = logged(before);
  // Who looks at a file twice within ten minutes has one entry, or two where
  // the ten minutes ended between.
  const once = steps.filter((step, i) => !step.startsWith('document.viewed') || steps.indexOf(step) === i);
  const expected = [
    'upload.infected Statement.pdf',
    ...sent.flatMap(({ title }) => ['document.uploaded', 'document.viewed', 'document.filed', 'version.marked_official'].map((step) => `${step} ${title}`)),
  ];
  check(JSON.stringify([...once].sort()) === JSON.stringify(expected.sort()), `the Activity log has these steps and no others: ${steps.join(', ')}`);
  await p.goto(`${base}/activity`);
  await shot('activity');
  await b.close();
})().catch((error) => { console.error(error); process.exit(1); });
