const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// W14.4 (D-249): a scan of 20 pages that holds five papers, found by the
// sheets between them, is checked, changed and split; the scan is kept. Also
// by hand, with the keyboard, on a phone. Against a running web server, a
// queue worker and an S3-compatible server; that the pages are found and the
// papers have the scan's own pages is in tests/splitting.rs, with the real
// tools. Usage: node tests/browser/splitting-flow.cjs <screenshot-dir>
const fs = require('fs');
const os = require('os');
const path = require('path');
const { execFileSync } = require('child_process');
const { noScroll, pictured, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-shots-'));
const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-files-'));
const scale = Number(process.env.SCALE || 1);

function totp(secret, t = Date.now()) {
  const bits = [...secret.replace(/=+$/, '')].map((c) => 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'.indexOf(c).toString(2).padStart(5, '0')).join('');
  const key = Buffer.from(bits.match(/.{8}/g).map((byte) => parseInt(byte, 2)));
  const counter = Buffer.alloc(8); counter.writeBigUInt64BE(BigInt(Math.floor(t / 1000 / 30)));
  const h = crypto.createHmac('sha1', key).update(counter).digest();
  const o = h[h.length - 1] & 0xf;
  return String(((h.readUInt32BE(o) & 0x7fffffff) % 1e6)).padStart(6, '0');
}

const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
function sql(query) { return execFileSync('psql', [db, '-At', '-c', query]).toString().trim(); }
function check(ok, what) { if (!ok) throw new Error(`failed: ${what}`); console.log(`ok: ${what}`); }

/** As the worker does when it has drawn `pictures` of the item `name` and looked at its pages: its containers are not here. */
function looked(name, pictures, papers) {
  const [company, version, folder] = sql(`SELECT v.company_id, v.id, c.storage_folder FROM documents d JOIN versions v ON v.document_id = d.id JOIN companies c ON c.id = d.company_id WHERE d.title = '${name}'`).split('|');
  const key = (page) => `${folder}/page-${page}-of-${version}`;
  execFileSync('python3', ['-c', `
import base64, boto3, json, sys
to = boto3.client("s3", endpoint_url="http://127.0.0.1:9000", region_name="us-east-1", aws_access_key_id="dev-worker-derived", aws_secret_access_key="dev-worker-derived")
for key, picture in json.load(sys.stdin).items():
    to.put_object(Bucket="recordant-derived", Key=key, Body=base64.b64decode(picture))`],
  { input: JSON.stringify(Object.fromEntries(pictures.map((picture, i) => [key(i + 1), picture.toString('base64')]))) });
  for (const [i, picture] of pictures.entries()) {
    sql(`INSERT INTO derived_files (company_id, id, version_id, kind, page, storage_key, sha256, size_bytes, media_type)
         VALUES ('${company}', new_ulid(), '${version}', 'preview', ${i + 1}, '${key(i + 1)}', repeat('a', 64), ${picture.length}, 'image/jpeg')`);
  }
  sql(`INSERT INTO previews (company_id, version_id, pages, ready) VALUES ('${company}', '${version}', ${pictures.length}, ${pictures.length})`);
  sql(`INSERT INTO version_findings (company_id, version_id, text_of, papers) VALUES ('${company}', '${version}', now(), ${papers ? `'${papers}'` : 'NULL'})`);
}

(async () => {
  const b = await launch();
  console.log('screenshots in', dir);
  const p = await b.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
  const shot = async (name) => { await p.waitForLoadState('networkidle'); await pictured(p, `${dir}/${name}.png`, { fullPage: false }); };
  await p.goto('http://127.0.0.1:8000/login');
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', 'correct horse battery');
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  const secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');

  // The guide has the sheet to print.
  await p.goto('http://127.0.0.1:8000/scanning');
  const [sheet] = await Promise.all([p.waitForEvent('download'), p.getByRole('link', { name: 'Download the separator sheet' }).click()]);
  check(fs.readFileSync(await sheet.path()).subarray(0, 5).toString() === '%PDF-', `the sheet is there to print: ${sheet.suggestedFilename()}`);
  await shot('scanning-many');

  // Five papers with a sheet between each two, as a scanner leaves them.
  const drawing = await (await b.newContext({ viewport: { width: 600, height: 848 } })).newPage();
  const draw = async (html) => {
    await drawing.setContent(`<body style="font: 16px serif; margin: 60px">${html}`);
    return drawing.screenshot({ type: 'jpeg', quality: 70 });
  };
  const papers = 'ppppspppsppppsppsppp';
  const pictures = [];
  let paper = 1;
  for (const [i, kind] of [...papers].entries()) {
    if (kind === 's') paper += 1;
    pictures.push(await draw(kind === 's'
      ? '<div style="border: 14px solid; padding: 180px 20px; font: bold 40px sans-serif; text-align: center">NEXT DOCUMENT</div>'
      : `<h1>Delivery receipt ${1040 + paper}</h1><p>Page ${i + 1} of the pile. Received in good order and condition.</p>${'<p>12 boxes of bond paper, short, 70 gsm, at 1,175.00 pesos.</p>'.repeat(9)}`));
  }
  await drawing.context().close();
  const send = async (name, byte) => {
    fs.writeFileSync(path.join(files, name), Buffer.concat([Buffer.from('%PDF-1.4\n'), Buffer.alloc(50000, byte)]));
    await p.setInputFiles('[data-testid=upload-input]', path.join(files, name));
    await p.locator('ul[aria-label="Inbox items"] li', { hasText: name }).getByText('Ready').waitFor({ timeout: 30000 });
  };
  const item = (name) => p.locator('ul[aria-label="Inbox items"] li', { hasText: name });
  await p.goto('http://127.0.0.1:8000/inbox'); await p.waitForLoadState('networkidle');
  await send('Monday.pdf', 'a');
  looked('Monday.pdf', pictures, papers);
  await p.reload(); await item('Monday.pdf').getByRole('link').click();
  await p.getByText('This looks like 5 Documents in one scan').waitFor();
  await shot('split-found');
  await p.setViewportSize({ width: 390, height: 844 }); await noScroll(p, 'the notice on a phone'); await shot('split-found-phone');
  await p.setViewportSize({ width: 1440, height: 900 });

  await reach(p, p.getByRole('button', { name: 'Check the split' }), 'Check the split'); await p.keyboard.press('Enter');
  const parts = async () => (await p.locator('section[aria-labelledby="split-title"] h3').allTextContents()).join(' | ');
  const found = 'Document 1, pages 1 to 4 | Document 2, pages 6 to 8 | Document 3, pages 10 to 13 | Document 4, pages 15 and 16 | Document 5, pages 18 to 20';
  check(await parts() === found, `each paper has its pages: ${await parts()}`);
  check(await p.getByRole('heading', { name: 'Split Monday.pdf' }).evaluate((heading) => heading === document.activeElement), 'the keyboard goes with it');
  await p.getByAltText('Page 5', { exact: true }).waitFor(); await shot('split-check');
  for (const [name, width, height] of [['narrow', 1100, 800], ['phone', 390, 844]]) {
    await p.setViewportSize({ width, height }); await noScroll(p, `the split at ${width}px`); await shot(`split-check-${name}`);
  }
  await p.setViewportSize({ width: 1440, height: 900 });

  // What was found is only proposed: a paper is joined, a page left out and put back.
  await reach(p, p.getByRole('button', { name: 'Join previous: page 18' }), 'Join page 18'); await p.keyboard.press('Enter');
  check((await parts()).endsWith('Document 4, pages 15 and 16 and 18 to 20'), 'two of them are one');
  check(await p.getByRole('button', { name: 'Start here: page 18', exact: true }).evaluate((button) => button === document.activeElement), 'and the keyboard stays on the page');
  await p.keyboard.press('Enter');
  await p.getByRole('button', { name: 'Leave out: page 20', exact: true }).click();
  check((await parts()).endsWith('Document 5, pages 18 and 19'), 'a page is left out');
  await p.getByRole('button', { name: 'Put back: page 20' }).click();
  await p.getByRole('button', { name: 'Cancel' }).click();
  check(await p.getByRole('button', { name: 'Check the split' }).evaluate((button) => button === document.activeElement), 'cancelled, nothing is split and the keyboard is back');
  await p.getByRole('button', { name: 'Check the split' }).click();
  await p.getByRole('button', { name: 'Split into 5 Documents' }).click();
  await p.getByText('Split into 5. Each one is here once it is checked.').waitFor();
  for (let n = 1; n <= 5; n += 1) await item(`Monday, part ${n}.pdf`).getByText('Ready').waitFor({ timeout: 60000 });
  check(await p.locator('ul[aria-label="Inbox items"] li').count() === 5, 'five items are in the Inbox, and the scan is not');
  await p.getByText('Split scans (1)').click();
  await p.getByText(/^Split by .* · kept$/).waitFor(); await shot('split-done');
  check(sql(`SELECT count(*) FROM documents d JOIN versions v ON v.document_id = d.id JOIN original_files o ON o.version_id = v.id WHERE d.title = 'Monday.pdf' AND d.trashed_at IS NULL AND o.size_bytes = 50009`) === '1', 'the scan is kept as it came');

  // Where nothing was found, someone chooses the pages.
  await send('Tuesday.pdf', 'b');
  looked('Tuesday.pdf', pictures.slice(0, 3), null);
  await p.reload(); await item('Tuesday.pdf').getByRole('link').click();
  await p.getByRole('button', { name: 'Split this scan' }).click();
  await p.getByRole('button', { name: 'Split', exact: true }).click();
  await p.getByRole('alert').getByText('Start a second Document on one of the pages.').waitFor();
  await shot('split-by-hand');
  await p.getByRole('button', { name: 'Start here: page 2', exact: true }).click();
  await p.getByRole('button', { name: 'Leave out: page 3', exact: true }).click();
  await p.getByRole('button', { name: 'Split into 2 Documents' }).click();
  await item('Tuesday, part 2.pdf').getByText('Ready').waitFor({ timeout: 60000 });
  check(sql(`SELECT string_agg(pages, ' ' ORDER BY s.id) FROM scan_parts s JOIN documents d ON d.id = s.scan_id WHERE d.title = 'Tuesday.pdf'`) === '1 2', 'the papers are the pages that were chosen');

  // Put back, the scan is an item as any other, and its papers stay.
  await p.getByText('Split scans (2)').click();
  await p.getByRole('button', { name: 'Put back: Tuesday.pdf' }).click();
  await p.getByText('Back in the Inbox.').waitFor(); await item('Tuesday.pdf').waitFor();
  check(await item('Tuesday, part 1.pdf').count() === 1, 'the scan is back beside its papers');

  // Filed, a paper says which pages of a scan it is.
  await item('Monday, part 2.pdf').getByRole('link').click();
  await p.locator('form[aria-label="File Monday, part 2.pdf"]').waitFor();
  await p.fill('#document_type', 'Supporting Document');
  await p.click('#folder'); await p.getByRole('option', { name: 'General' }).click();
  await p.click('button:has-text("File document")');
  await item('Monday, part 2.pdf').waitFor({ state: 'detached' });
  await p.goto(`http://127.0.0.1:8000/documents/${sql("SELECT id FROM documents WHERE status = 'filed' ORDER BY filed_at DESC LIMIT 1")}`);
  await p.getByText('It was split off a scan: pages 6 to 8.').waitFor(); await shot('split-off-document');

  // Whoever deletes it for good is told that the scan goes too.
  sql("UPDATE documents SET trashed_at = now(), trashed_by = filed_by WHERE status = 'filed' AND title = 'Monday, part 2'");
  await p.goto('http://127.0.0.1:8000/trash');
  await p.getByRole('button', { name: 'Delete permanently: Monday, part 2' }).click();
  await p.getByRole('dialog').getByText('This was split off a scan. The scan has the same pages, so it is deleted too.').waitFor(); await shot('split-off-delete');

  await b.close();
})().catch((e) => { console.error(e); process.exit(1); });
