const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of what a file looks like on its Document's page (W3.6,
// D-192). Jose, Staff, uploads Versions, and their pages come to the page by
// themselves: a PDF of three pages, which he turns by keyboard, and a CSV as
// text he can scroll; a damaged PDF says why it is not shown. A page storage
// does not give can be asked for again. Vera, a Viewer, sees the Official
// Version's pages, on a phone too, and one entry in the log says so. The pages
// are put there by hand: the worker that makes them needs our containers, and
// tests/pictures.rs runs it.
// Needs the web server and the scan worker on a fresh database with the demo
// seed, as scripts/browser-flows.sh makes them; the check adds the people, the
// Folder and the Document with `psql`.
// Usage: node tests/browser/preview-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured, reach } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-preview-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const finance = '01KC00000000000000000FDP01';
const lease = '01KC0000000000000000DCP101';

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
  await withTheApp(p);
  const secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
}

/** A small PDF, which `words` make another than the last. */
function pdf(words) {
  const objects = ['<</Type/Catalog/Pages 2 0 R>>', '<</Type/Pages/Count 1/Kids[3 0 R]>>', '<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]>>', `(${words})`];
  let file = '%PDF-1.4\n'; const places = [];
  objects.forEach((object, n) => { places.push(file.length); file += `${n + 1} 0 obj\n${object}\nendobj\n`; });
  const list = file.length;
  file += `xref\n0 ${places.length + 1}\n0000000000 65535 f \n${places.map(place => `${String(place).padStart(10, '0')} 00000 n \n`).join('')}trailer<</Size ${places.length + 1}/Root 1 0 R>>\nstartxref\n${list}\n%%EOF\n`;
  return Buffer.from(file, 'latin1');
}

/** As the worker does when it has made the pages of Version `number`; with none, it says why. */
function made(number, pages, type, problem) {
  const version = sql(`SELECT id FROM versions WHERE document_id = '${lease}' AND number = ${number}`);
  const folder = sql(`SELECT storage_folder FROM companies WHERE id = '${company}'`);
  pages.forEach((content, at) => {
    const key = `${folder}/page-${number}-${at + 1}`;
    execFileSync('python3', ['-c', `
import boto3, sys
boto3.client("s3", endpoint_url="http://127.0.0.1:9000", region_name="us-east-1", aws_access_key_id="dev-worker-derived", aws_secret_access_key="dev-worker-derived").put_object(
    Bucket="recordant-derived", Key=sys.argv[1], Body=sys.stdin.buffer.read())`, key], { input: content });
    sql(`INSERT INTO derived_files (company_id, id, version_id, kind, page, storage_key, sha256, size_bytes, media_type)
         VALUES ('${company}', new_ulid(), '${version}', 'preview', ${at + 1}, '${key}', repeat('a', 64), ${content.length}, '${type}')`);
  });
  sql(`INSERT INTO previews (company_id, version_id, pages, ready, problem)
       VALUES ('${company}', '${version}', ${pages.length}, ${pages.length}, ${problem ? `'${problem}'` : 'NULL'})`);
}

(async () => {
  for (const [name, email, role] of [['Jose Reyes', 'jose@acme.test', 'Staff'], ['Vera Cruz', 'vera@acme.test', 'Viewer']]) {
    sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
         SELECT '${name}', '${email}', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'
         ON CONFLICT DO NOTHING`);
    sql(`INSERT INTO memberships (company_id, user_id, role_id)
         SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = '${role}'
         WHERE u.email = '${email}' ON CONFLICT DO NOTHING`);
  }
  sql(`INSERT INTO folders (company_id, id, parent_id, name, restricted) VALUES ('${company}', '${finance}', NULL, 'Finance', false)`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRP1' || CASE name WHEN 'Staff' THEN 1 ELSE 2 END, '${finance}', id,
              CASE name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
       FROM roles WHERE company_id = '${company}' AND name IN ('Staff', 'Viewer')`);
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
       SELECT '${company}', '${lease}', 'Lease of Unit 3B', u.id, 'filed', '${finance}', now(), t.id
       FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract' WHERE u.email = 'demo@acme.test'`);

  // A page that storage does not give is one of the errors below.
  const b = await launch({ expected: /503|Failed to load resource/ });
  console.log('screenshots in', dir);
  const errs = [];
  const person = async email => {
    const p = await (await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale })).newPage();
    p.on('pageerror', error => errs.push(`${email}: ${error.message}`));
    await signIn(p, email);
    return p;
  };
  const open = async p => { await p.goto(`${base}/documents/${lease}`); await p.waitForLoadState('networkidle'); };
  const preview = p => p.getByRole('region', { name: /^Preview/ });
  /** Page `n` is there: loaded, and a picture of some size. */
  const seen = async (p, n, file) => {
    const picture = preview(p).getByAltText(`Page ${n} of ${file}`);
    await picture.waitFor({ timeout: 60000 });
    check(await picture.evaluate(image => image.complete && image.naturalWidth > 500), `page ${n} of ${file} is shown`);
  };
  const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-files-'));
  const file = (name, bytes) => { fs.writeFileSync(path.join(files, name), bytes); return path.join(files, name); };
  // What the pages of the lease look like.
  const drawn = [];
  const paper = await (await b.newContext({ viewport: { width: 1000, height: 1414 } })).newPage();
  for (const page of [1, 2, 3]) {
    await paper.setContent(`<body style="font: 20px serif; margin: 100px"><h1>Lease of Unit 3B, page ${page}</h1>${Array.from({ length: 20 }, (_, line) => `<p>${page}.${line + 1} The lessee keeps the unit in good order and pays the rent on time.</p>`).join('')}`);
    drawn.push(await paper.screenshot({ type: 'jpeg', quality: 80 }));
  }
  await paper.context().close();
  const jose = await person('jose@acme.test');
  const upload = async chosen => {
    const chooser = jose.waitForEvent('filechooser');
    await jose.getByRole('button', { name: 'Upload new version' }).click();
    await (await chooser).setFiles(chosen);
    await jose.getByText(`${path.basename(chosen)} was added as a Draft.`).waitFor({ timeout: 60000 });
  };

  // 1. A PDF: its pages come by themselves, one at a time.
  await open(jose);
  check(await preview(jose).count() === 0, 'a Document without a Version has no preview');
  await upload(file('lease.pdf', pdf('lease')));
  await jose.getByText('The preview is being made. It is usually here within a minute.').waitFor();
  await pictured(jose, `${dir}/0-soon.png`);
  // The page asks until it is there, but not while it is being left; one that
  // stays after all, as with a download, asks again.
  let asked = 0;
  const asking = request => { if (request.headers()['x-inertia-partial-data']) asked += 1; };
  jose.on('request', asking);
  await jose.waitForRequest(request => 'x-inertia-partial-data' in request.headers());
  await jose.evaluate(() => { window.dispatchEvent(new Event('beforeunload')); });
  asked = 0; await jose.waitForTimeout(4000);
  check(asked === 0, 'a page that is being left asks for nothing');
  await jose.waitForRequest(request => 'x-inertia-partial-data' in request.headers()); check(true, 'and asks again when it stays');
  jose.off('request', asking);
  check(sql(`SELECT count(*) FROM jobs WHERE queue = 'pictures'`) === '1', 'the worker is told');
  made(1, drawn, 'image/jpeg');
  await seen(jose, 1, 'lease.pdf');
  await jose.getByText('Page 1 of 3').waitFor();
  check(await jose.getByRole('button', { name: 'Previous page' }).isDisabled(), 'nothing is before the first');
  await pictured(jose, `${dir}/1-pdf.png`);
  await reach(jose, jose.getByRole('button', { name: 'Next page' }), 'Next page');
  await jose.keyboard.press('Enter'); await seen(jose, 2, 'lease.pdf');
  // One page cannot be had, and then can.
  await jose.route('**/pages/3', route => route.fulfill({ status: 503, body: '' }));
  await jose.keyboard.press('Enter'); await jose.getByText('This page can’t be shown right now.').waitFor();
  check(await jose.getByRole('button', { name: 'Next page' }).isDisabled(), 'and nothing is after the last');
  await pictured(jose, `${dir}/2-not-now.png`);
  await jose.getByRole('button', { name: 'Try again' }).click(); await seen(jose, 3, 'lease.pdf');

  // 2. What is text shows as text, and what cannot be shown says why.
  sql(`UPDATE version_states SET state = 'official' WHERE document_id = '${lease}'`);
  await open(jose);
  const rent = Buffer.from(`Month,Rent,Paid by\n${Array.from({ length: 60 }, (_, n) => `Month ${n + 1},"35,000.00",Peñaflor Trading`).join('\n')}\n`);
  await upload(file('rent.csv', rent));
  made(2, [rent], 'text/plain; charset=utf-8');
  await seen(jose, 1, 'lease.pdf'); check(true, 'the Official Version stays the one shown');
  await jose.getByRole('button', { name: 'Preview v2' }).click();
  const text = jose.getByRole('textbox', { name: 'The text of rent.csv' });
  await text.waitFor({ timeout: 60000 });
  check((await text.inputValue()).includes('Month 60,"35,000.00",Peñaflor Trading'), 'a CSV shows as its text');
  await pictured(jose, `${dir}/3-text.png`);
  await reach(jose, text, 'the text');
  // Not every browser scrolls such a box with the same key.
  let with_key = null;
  for (const key of ['PageDown', 'Space', 'End', 'Control+End', ...Array(40).fill('ArrowDown')]) {
    await jose.keyboard.press(key); await jose.waitForTimeout(100);
    if (await jose.evaluate(() => document.activeElement.scrollTop > 0)) { with_key = key; break; }
  }
  check(with_key !== null, `and scrolls by keyboard, with ${with_key}`);
  await upload(file('plan.pdf', pdf('plan')));
  made(3, [], '', 'unreadable');
  await jose.getByRole('button', { name: 'Preview v3' }).click();
  await jose.getByText('This file couldn’t be read, so there is nothing to show. It may be damaged. Download the file to see it.').waitFor({ timeout: 60000 });
  check(true, 'one that cannot be shown says why');
  await pictured(jose, `${dir}/4-damaged.png`);

  // 3. Vera sees the Official Version's pages, and nothing of the others.
  const vera = await person('vera@acme.test');
  await open(vera); await seen(vera, 1, 'lease.pdf');
  await vera.getByRole('button', { name: 'Next page' }).click(); await seen(vera, 2, 'lease.pdf');
  await pictured(vera, `${dir}/5-view.png`);
  await vera.setViewportSize({ width: 390, height: 844 }); await noScroll(vera, 'the preview on a phone'); await pictured(vera, `${dir}/6-phone.png`);
  const answers = await vera.evaluate(async lease => Promise.all([1, 2, 3].map(async version => (await fetch(`/documents/${lease}/versions/${version}/pages/1`)).status)), lease);
  check(JSON.stringify(answers) === '[200,404,404]', 'the pages of a Draft are not there for her');
  check(sql(`SELECT count(*) FROM activity_log WHERE action = 'document.viewed' AND subject_id = '${lease}' AND version = 1 AND actor_id = (SELECT id FROM users WHERE email = 'vera@acme.test')`) === '1', 'and the log says once that she viewed it');

  console.log('page errors:', JSON.stringify(errs));
  await b.close();
  if (errs.length) process.exit(1);
})().catch(e => { console.error(e); process.exit(1); });
