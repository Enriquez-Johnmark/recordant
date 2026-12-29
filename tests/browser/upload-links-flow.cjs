const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of guest upload links (W12.3, D-254): Demo turns them on,
// makes one for a client and copies it; she opens it without an account and
// sends three files, one more is too large, and in another browser the link
// opens nothing. She is done, and it is used up for her too. The files wait
// in Demo's Inbox with her name, the Activity log says it, and Demo ends
// another link.
// Needs the web server, the scan worker and the S3-compatible server on a
// fresh database with the demo seed, as scripts/browser-flows.sh makes it.
// Usage: node tests/browser/upload-links-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-upload-links-'));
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

/** A small PDF, which `words` make another than the last. */
function pdf(words) {
  const objects = ['<</Type/Catalog/Pages 2 0 R>>', '<</Type/Pages/Count 1/Kids[3 0 R]>>', '<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]>>', `(${words})`];
  let file = '%PDF-1.4\n'; const places = [];
  objects.forEach((object, n) => { places.push(file.length); file += `${n + 1} 0 obj\n${object}\nendobj\n`; });
  const list = file.length;
  file += `xref\n0 ${places.length + 1}\n0000000000 65535 f \n${places.map(place => `${String(place).padStart(10, '0')} 00000 n \n`).join('')}trailer<</Size ${places.length + 1}/Root 1 0 R>>\nstartxref\n${list}\n%%EOF\n`;
  return Buffer.from(file, 'latin1');
}

(async () => {
  const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-files-'));
  const named = (name, content) => { const file = path.join(files, name); fs.writeFileSync(file, content); return file; };
  const [october, november, december, large] = [named('Statement October.pdf', pdf('october')), named('Statement November.pdf', pdf('november')), named('Statement December.pdf', pdf('december')), named('All of 2026.pdf', Buffer.alloc(11 * 1024 * 1024, 'x'))];

  const b = await launch();
  console.log('screenshots in', dir);
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);
  const wide = p => p.setViewportSize({ width: 1440, height: 900 });
  const phone = async (p, what, name) => {
    await p.setViewportSize({ width: 390, height: 844 }); await noScroll(p, `${what} on a phone`); await shot(p, name); await wide(p);
  };
  const page = async () => (await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale })).newPage();
  const go = async (p, where) => { const answer = await p.goto(`${base}${where}`); await p.waitForLoadState('networkidle'); return answer; };
  const choose = async (p, within, label, option) => {
    await within.getByLabel(label).click();
    await p.getByRole('option', { name: option, exact: true }).click();
    await p.getByRole('listbox').waitFor({ state: 'hidden' });
  };

  // 1. Demo turns them on, with the password.
  const demo = await page();
  await demo.goto(`${base}/login`);
  await demo.fill('#email', 'demo@acme.test'); await demo.fill('#password', password); await demo.click('button[type=submit]');
  await demo.waitForURL('**/mfa/setup'); await withTheApp(demo);
  await demo.fill('#code', totp((await demo.textContent('code')).trim())); await demo.click('button[type=submit]');
  await demo.waitForURL('**/mfa/recovery-codes'); await demo.check('#saved'); await demo.click('button[type=submit]');
  await demo.waitForURL('**/inbox'); await demo.waitForLoadState('networkidle');
  check(await demo.getByRole('link', { name: 'Upload links for people outside' }).count() === 0, 'the Inbox says nothing of them while they are off');
  await go(demo, '/upload-links');
  await demo.getByText('Your company doesn’t use upload links.').waitFor();
  await go(demo, '/company-settings');
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0')`);
  await demo.getByRole('button', { name: 'Turn upload links on' }).click();
  await demo.fill('#reentry-password', password); await demo.getByRole('button', { name: 'Continue' }).click();
  await demo.getByRole('button', { name: 'Turn upload links off' }).waitFor();
  await shot(demo, '01-settings'); await phone(demo, 'the settings', '02-settings-phone');

  // 2. He makes one, which is shown once.
  await go(demo, '/inbox');
  await demo.getByRole('link', { name: 'Upload links for people outside' }).click(); await demo.waitForURL('**/upload-links');
  await demo.getByText('None in the last 30 days.').waitFor();
  const make = async (who, what, less) => {
    await demo.getByRole('button', { name: 'Make an upload link' }).click();
    const making = demo.getByRole('region', { name: 'New upload link' });
    if (!less) {
      await making.getByRole('button', { name: 'Make the link' }).click();
      await making.getByText('Say who it is for.').waitFor();
      check(await making.getByLabel('Who it is for').evaluate(input => input === document.activeElement), 'the first thing to put right has the focus');
      await shot(demo, '03-make'); await phone(demo, 'the form', '04-make-phone');
      await choose(demo, making, 'Each up to', '10 MB');
    }
    await making.getByLabel('Who it is for').fill(who); await making.getByLabel('What they should send').fill(what);
    await making.getByRole('button', { name: 'Make the link' }).click();
    await making.waitFor({ state: 'hidden' });
    return new URL(await demo.locator('[data-new-key]').textContent()).pathname;
  };
  const link = await make('Ana Reyes', 'Bank statements for October and November');
  check(await demo.locator('[data-copy-now]').evaluate(heading => heading === document.activeElement), 'what is to be copied has the focus');
  await shot(demo, '05-made'); await phone(demo, 'the new link', '06-made-phone');

  // 3. She opens it, without an account.
  const ana = await page();
  check((await go(ana, link)).status() === 200, 'it opens');
  check(await ana.getByRole('heading', { name: /^Send files to Dela Cruz/ }).isVisible() && await ana.getByText('Bank statements for October and November').isVisible(), 'it says who asks and for what');
  check(!(await ana.content()).includes('Ana Reyes'), 'and not whom Demo made it for');
  await shot(ana, '07-send'); await phone(ana, 'the page of the link', '08-send-phone');
  await ana.getByTestId('send-files').setInputFiles([october, november, large]);
  await ana.getByRole('alert').getByText('Too large, at most 10 MB: All of 2026.pdf.').waitFor();
  const hers = ana.getByRole('list', { name: 'Your files' });
  const sent = name => hers.getByRole('listitem').filter({ hasText: name }).getByText('Sent', { exact: true });
  await sent('Statement October.pdf').waitFor({ timeout: 60000 });
  await sent('Statement November.pdf').waitFor({ timeout: 60000 });
  await ana.getByText('3 more files, up to 10 MB each.').waitFor();

  // 4. In another browser it opens nothing, as one that never was.
  const other = await page();
  check((await go(other, link)).status() === 404, 'in another browser it is not there');
  await other.getByRole('heading', { name: 'This link opens nothing' }).waitFor();
  await shot(other, '09-gone'); await phone(other, 'a link that opens nothing', '10-gone-phone');

  // 5. She sends one more, and is done.
  await ana.reload(); await ana.waitForLoadState('networkidle');
  await ana.getByTestId('send-files').setInputFiles(december);
  await sent('Statement December.pdf').waitFor({ timeout: 60000 });
  await shot(ana, '11-sent'); await phone(ana, 'what she sent', '12-sent-phone');
  await ana.getByRole('button', { name: 'I’m done' }).click();
  await ana.getByRole('heading', { name: 'Sent', exact: true }).waitFor();
  await shot(ana, '13-done');
  await ana.reload(); await ana.getByRole('heading', { name: 'Sent', exact: true }).waitFor();
  check((await go(other, link)).status() === 404, 'and nobody can use it any more');

  // 6. They wait in Demo's Inbox, with her name.
  await go(demo, '/inbox');
  const item = demo.locator('ul[aria-label="Inbox items"] li', { hasText: 'Statement October.pdf' });
  await item.getByText(/Upload link · Ana Reyes/).waitFor();
  await item.getByRole('link').click({ timeout: 60000 });
  await demo.locator('form[aria-label="File Statement October.pdf"]').getByText('Ana Reyes, who is outside the company, sent it through an upload link.').waitFor();
  await shot(demo, '14-inbox'); await phone(demo, 'the filing form', '15-inbox-phone');
  await go(demo, '/activity');
  check(await demo.getByText('Ana Reyes (outside the company) uploaded Statement October.pdf').filter({ visible: true }).isVisible(), 'the Activity log says that she sent it');
  await shot(demo, '16-activity');

  // 7. Another is ended.
  await go(demo, '/upload-links');
  await make('Ben Go of Go Trading and Sons', 'The signed lease', true);
  const row = demo.getByRole('listitem').filter({ hasText: 'Ben Go' });
  await row.getByRole('button', { name: 'End the link for Ben Go of Go Trading and Sons' }).click();
  await shot(demo, '17-ending'); await phone(demo, 'the list', '18-list-phone');
  await row.getByRole('button', { name: 'Keep it' }).click();
  await row.getByRole('button', { name: 'End the link for Ben Go of Go Trading and Sons' }).click();
  await row.getByRole('button', { name: 'End the link', exact: true }).click();
  await row.getByText('Ended', { exact: true }).waitFor();
  const used = demo.getByRole('listitem').filter({ hasText: 'Ana Reyes' });
  check(await used.getByText('3 files arrived').isVisible() && await used.getByText('Used', { exact: true }).isVisible(), 'the page says what came through hers');
  await shot(demo, '19-list');

  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
