const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the client portal (W12.2, D-250): Demo invites a client of
// Acme, opens a Folder to her and asks her for a permit; she takes the link,
// sets up her sign-in, looks at a lease, downloads it and sends the permit,
// which is checked and waits in Demo's Inbox. Demo files it, reads what she
// did in the Activity log and ends her access, and it opens nothing. What the
// picture jobs make is put there as they do it; tests/pictures.rs runs them.
// Needs the web server, the scan worker and the S3-compatible server on a
// fresh database with the demo seed, as scripts/browser-flows.sh makes it.
// Only a hash of a link's token is stored, so the check gives the invitation
// a known one, as opening the email would.
// Usage: node tests/browser/portal-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-portal-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const folder = '01KC00000000000000000FDP01';
const project = '01KC00000000000000000PRP01';
const lease = '01KC0000000000000000DCP101';
const draft = '01KC0000000000000000DCP102';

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

/** Set up an authenticator, as at every first sign-in. */
async function enrol(p, lands) {
  await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL(lands); await p.waitForLoadState('networkidle');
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

/** As the worker does when it has made the one page of the lease. */
function made(content) {
  const version = sql(`SELECT id FROM versions WHERE document_id = '${lease}' AND number = 1`);
  const key = `${sql(`SELECT storage_folder FROM companies WHERE id = '${company}'`)}/portal-page-1`;
  execFileSync('python3', ['-c', `
import boto3, sys
boto3.client("s3", endpoint_url="http://127.0.0.1:9000", region_name="us-east-1", aws_access_key_id="dev-worker-derived", aws_secret_access_key="dev-worker-derived").put_object(
    Bucket="recordant-derived", Key=sys.argv[1], Body=sys.stdin.buffer.read())`, key], { input: content });
  sql(`INSERT INTO derived_files (company_id, id, version_id, kind, page, storage_key, sha256, size_bytes, media_type)
       VALUES ('${company}', new_ulid(), '${version}', 'preview', 1, '${key}', repeat('a', 64), ${content.length}, 'image/jpeg')`);
  sql(`INSERT INTO previews (company_id, version_id, pages, ready) VALUES ('${company}', '${version}', 1, 1)`);
}

/** The password is asked for again, as it is some minutes after signing in. */
function asksAgain() {
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0')`);
}

(async () => {
  sql(`INSERT INTO folders (company_id, id, parent_id, name, restricted) VALUES ('${company}', '${folder}', NULL, 'Leases', true)`);
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id, document_date)
       SELECT '${company}', d.id, d.title, u.id, 'filed', '${folder}', now(), t.id, '2026-12-03'
       FROM (VALUES ('${lease}', 'Lease of Unit 3B'), ('${draft}', 'Lease of Unit 4A, not agreed')) d (id, title), users u
       JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract' WHERE u.email = 'demo@acme.test'`);
  sql(`INSERT INTO projects (company_id, id, name, code, status, created_by)
       SELECT '${company}', '${project}', 'Unit 3B fit-out', 'FO-26', 'active', id FROM users WHERE email = 'demo@acme.test'`);
  const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-files-'));
  const [file, permit] = [path.join(files, 'lease.pdf'), path.join(files, 'Mayors permit 2027.pdf')];
  fs.writeFileSync(file, pdf('lease')); fs.writeFileSync(permit, pdf('permit'));

  const b = await launch();
  console.log('screenshots in', dir);
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);
  const wide = p => p.setViewportSize({ width: 1440, height: 900 });
  const phone = async (p, what, name) => {
    await p.setViewportSize({ width: 390, height: 844 }); await noScroll(p, `${what} on a phone`); await shot(p, name); await wide(p);
  };
  const page = async () => (await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale })).newPage();
  const go = async (p, where) => { const answer = await p.goto(`${base}${where}`); await p.waitForLoadState('networkidle'); return answer; };
  const again = async p => { await p.fill('#reentry-password', password); await p.getByRole('button', { name: 'Continue' }).click(); };
  const choose = async (p, within, label, option) => {
    await within.getByLabel(label).click();
    await p.getByRole('option', { name: option }).click();
    await p.getByRole('listbox').waitFor({ state: 'hidden' });
  };
  const paper = await (await b.newContext({ viewport: { width: 1000, height: 1414 } })).newPage();
  await paper.setContent(`<body style="font: 20px serif; margin: 100px"><h1>Lease of Unit 3B</h1>${Array.from({ length: 20 }, (_, line) => `<p>${line + 1}. The lessee keeps the unit in good order and pays the rent on time.</p>`).join('')}`);
  const drawn = await paper.screenshot({ type: 'jpeg', quality: 80 });
  await paper.context().close();

  // 1. Demo invites a client.
  const demo = await page();
  await demo.goto(`${base}/login`);
  await demo.fill('#email', 'demo@acme.test'); await demo.fill('#password', password); await demo.click('button[type=submit]');
  await enrol(demo, '**/inbox');
  await go(demo, `/documents/${lease}`);
  const chooser = demo.waitForEvent('filechooser');
  await demo.getByRole('button', { name: 'Upload new version' }).click();
  await (await chooser).setFiles(file);
  await demo.getByText('lease.pdf was added as a Draft.').waitFor({ timeout: 60000 });
  made(drawn);
  sql(`UPDATE version_states SET state = 'official' WHERE document_id = '${lease}'`);
  await go(demo, '/people');
  await demo.getByRole('link', { name: 'Outside', exact: true }).click(); await demo.waitForURL('**/people/outside');
  await demo.getByText('Nobody yet.').waitFor();
  await shot(demo, '01-nobody');
  await demo.getByRole('button', { name: 'Invite someone' }).click();
  const inviting = demo.getByRole('region', { name: 'Invite someone outside' });
  await inviting.getByLabel('Name').fill('Nina Uy');
  await inviting.getByLabel('Email').fill('demo@acme.test');
  asksAgain();
  await inviting.getByRole('button', { name: 'Send invitation' }).click(); await again(demo);
  await inviting.locator('[role=alert]').waitFor();
  console.log('of a colleague:', await inviting.locator('[role=alert]').textContent());
  await shot(demo, '02-invite'); await phone(demo, 'the invitation', '03-invite-phone');
  await inviting.getByLabel('Email').fill('nina@uytrading.test');
  await inviting.getByRole('button', { name: 'Send invitation' }).click();
  const people = demo.getByRole('list', { name: 'People outside the company' });
  await people.getByText('Invited', { exact: true }).waitFor();
  check(await people.getByText('nina@uytrading.test').isVisible(), 'she is on the page, with her address');

  // 2. He opens a Folder to her.
  await go(demo, `/folders?folder=${folder}&tab=access`);
  const outside = demo.getByRole('region', { name: 'People outside the company' });
  await outside.getByText('Nobody outside can open it.').waitFor();
  await choose(demo, outside, 'Open it to', /Nina Uy/);
  await choose(demo, outside, 'They may', 'Look and download');
  asksAgain();
  await outside.getByRole('button', { name: 'Open to them' }).click(); await again(demo);
  await outside.getByText('Has not accepted the invitation yet').waitFor();
  await shot(demo, '04-access'); await phone(demo, 'the Access tab', '05-access-phone');

  // 3. She takes the link, chooses a password and a second step.
  const token = crypto.randomBytes(20).toString('hex');
  sql(`UPDATE outside_people SET token_hash = '${crypto.createHash('sha256').update(token).digest('hex')}' WHERE email = 'nina@uytrading.test'`);
  const nina = await page();
  await go(nina, `/portal/invitations/${token}`);
  check(await nina.getByText('Demo User invited you to the client portal.').isVisible(), 'the link says who invited her, and to what');
  await shot(nina, '08-invitation'); await phone(nina, 'the invitation', '09-invitation-phone');
  await nina.fill('#password', 'a quiet harbour in Iloilo'); await nina.fill('#password_confirmation', 'a quiet harbour in Iloilo');
  await nina.locator('form button[type=submit]').click();
  await enrol(nina, `**/portal/${company}`);

  // 4. Now she can be asked for something, and her pages say so.
  await go(demo, `/projects/${project}`);
  await demo.getByRole('region', { name: 'Requests' }).getByRole('button', { name: 'Ask for a Document' }).click();
  const asking = demo.getByRole('region', { name: 'Ask for a Document' });
  await choose(demo, asking, 'Document type', 'Permit / Licence');
  await asking.getByLabel('Who to ask').click();
  await shot(demo, '06-whom');
  if (!(await demo.getByRole('listbox').isVisible())) await asking.getByLabel('Who to ask').click();
  await demo.getByRole('option', { name: /Nina Uy/ }).click(); await demo.getByRole('listbox').waitFor({ state: 'hidden' });
  await asking.getByLabel('What is needed (optional)').fill("This year's mayor's permit");
  await asking.getByLabel('Needed by (optional)').fill('2099-01-31');
  await asking.getByRole('button', { name: 'Send request' }).click();
  await demo.getByRole('region', { name: 'Requests' }).getByText(/Asked of Nina Uy \(outside the company\)/).waitFor();
  await shot(demo, '07-asked');
  await go(nina, `/portal/${company}`);
  check(await nina.getByText("This year's mayor's permit", { exact: true }).isVisible() && await nina.getByText('Permit / Licence · Asked by Demo User · Needed by Jan 31, 2099').isVisible(), 'she reads what is asked of her');
  await shot(nina, '10-portal'); await phone(nina, 'the portal', '11-portal-phone');
  await nina.getByRole('link', { name: 'Leases' }).click(); await nina.waitForURL('**/folders/*');
  await nina.getByText('1 document', { exact: true }).waitFor();
  check(!(await nina.content()).includes('Unit 4A'), 'a Document with no Official Version is not there');
  await shot(nina, '12-folder'); await phone(nina, 'the Folder', '13-folder-phone');
  await nina.getByRole('link', { name: 'Lease of Unit 3B' }).click(); await nina.waitForURL('**/documents/*');
  const picture = nina.getByAltText('Page 1 of lease.pdf');
  await picture.waitFor();
  check(await picture.evaluate(image => image.complete && image.naturalWidth > 500), 'she sees the page');
  await shot(nina, '14-document'); await phone(nina, 'the Document', '15-document-phone');
  const saved = nina.waitForEvent('download');
  await nina.getByRole('link', { name: 'Download' }).click();
  check(fs.readFileSync(await (await saved).path()).equals(fs.readFileSync(file)), 'the file comes as it is');

  // 5. The company's own pages are closed to her.
  await go(nina, '/inbox');
  check(nina.url() === `${base}/portal/${company}`, 'the Inbox sends her to her own pages');
  for (const where of ['/folders', '/people', '/activity', `/documents/${lease}`]) check((await nina.goto(`${base}${where}`)).status() === 403, `${where} is not hers`);

  // 6. She sends what was asked for.
  await go(nina, `/portal/${company}`);
  await nina.locator('[data-testid^=send-]').setInputFiles(permit);
  const sent = nina.getByRole('region', { name: 'What you sent' });
  await sent.getByText('Received').waitFor({ timeout: 60000 });
  check(await sent.getByText('Mayors permit 2027.pdf').isVisible(), 'she sees that it arrived');
  await shot(nina, '16-sent'); await phone(nina, 'what she sent', '17-sent-phone');

  // 7. It waits in Demo's Inbox, and the form knows what it is for.
  await go(demo, '/inbox');
  await demo.locator('ul[aria-label="Inbox items"] li', { hasText: 'Mayors permit 2027.pdf' }).getByRole('link').click();
  const filing = demo.locator('form[aria-label="File Mayors permit 2027.pdf"]');
  await filing.getByText('who is outside the company, sent it in the client portal, for Unit 3B fit-out.').waitFor();
  check((await filing.locator('#document_type').inputValue()).includes('Permit'), 'the type that was asked for is chosen');
  check(await filing.getByText('Choose how it belongs.').isVisible(), 'and it says what is still missing');
  await shot(demo, '18-inbox'); await phone(demo, 'the filing form', '19-inbox-phone');
  await choose(demo, filing, 'How it belongs', 'Permit or licence of');
  check(await filing.getByText('Choose how it belongs.').count() === 0, 'until it is chosen');
  await demo.click('#folder'); await demo.getByRole('option', { name: 'General' }).click(); await demo.getByRole('listbox').waitFor({ state: 'hidden' });
  await filing.getByRole('button', { name: 'File document' }).click();
  await filing.waitFor({ state: 'hidden' });
  await go(demo, `/projects/${project}`);
  check(await demo.getByRole('region', { name: 'Requests' }).getByText('Nobody is asked for a Document.').isVisible(), 'filed, it answers the request');
  check(await demo.getByRole('link', { name: 'Mayors permit 2027' }).first().isVisible(), 'and is on the page of the Project');
  await go(nina, `/portal/${company}`);
  check(await nina.getByRole('heading', { name: 'Asked of you' }).count() === 0, 'and nothing is asked of her any more');

  // 8. What she did is in the log, and her access ends.
  await go(demo, '/activity');
  await shot(demo, '20-activity');
  check(await demo.getByText('Nina Uy (outside the company) uploaded Mayors permit 2027.pdf').filter({ visible: true }).isVisible(), 'the Activity log says that she sent it, and that she is outside');
  await go(demo, '/people/outside');
  check(await people.getByText('Has access').isVisible() && await people.getByRole('link', { name: 'Leases' }).isVisible(), 'the page says what she can open');
  await shot(demo, '21-inside'); await phone(demo, 'the people outside', '22-inside-phone');
  await people.getByRole('button', { name: 'End access of Nina Uy' }).click();
  await shot(demo, '23-ending');
  await people.getByRole('button', { name: 'Keep it' }).click();
  await people.getByRole('button', { name: 'End access of Nina Uy' }).click();
  await people.getByRole('button', { name: 'End access', exact: true }).click();
  await people.getByText('Ended', { exact: true }).waitFor();
  check((await nina.goto(`${base}/portal/${company}`)).status() === 404, 'her portal opens nothing any more');
  await go(nina, '/portal');
  await nina.getByText('No company has opened its client portal to you.').waitFor();
  await shot(nina, '24-ended'); await phone(nina, 'a portal that ended', '25-ended-phone');

  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
