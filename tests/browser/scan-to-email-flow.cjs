const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of scan to email (W10.4, D-256): Demo makes the company's
// address and approves a copier for Jose's Inbox. The copier's scan arrives
// there, and one from a copier nobody approved is held until Demo lets it in
// and approves it. One that only says it is from the copier can't be approved,
// and is removed. The address is replaced, then stopped.
// Needs the web server, the scan worker and the S3-compatible server on a
// fresh database with the demo seed, as scripts/browser-flows.sh makes it.
// Usage: node tests/browser/scan-to-email-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-scan-to-email-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const JOSE = 'Jose Reyes';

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

/** Puts an email in the bucket, as the mail service does, and has the worker look. */
function send({ from, to, proven = true, name, words }) {
  const email = [
    `Authentication-Results: amazonses.com; dmarc=${proven ? 'pass' : 'fail'} header.from=${from.split('@')[1]}`,
    `From: Copier <${from}>`, `To: ${to}`, 'Subject: Scan', 'MIME-Version: 1.0', 'Content-Type: multipart/mixed; boundary="b"', '',
    '--b', 'Content-Type: text/plain', '', 'Scanned.',
    '--b', `Content-Type: application/pdf; name="${name}"`, `Content-Disposition: attachment; filename="${name}"`, 'Content-Transfer-Encoding: base64', '', pdf(words).toString('base64').replace(/.{76}/g, '$&\r\n'), '--b--', '',
  ].join('\r\n');
  execFileSync('python3', ['-c', `
import sys, boto3
boto3.client("s3", endpoint_url="http://127.0.0.1:9000", region_name="us-east-1", aws_access_key_id="dev-tests-mail", aws_secret_access_key="dev-tests-mail").put_object(
    Bucket="recordant-mail", Key="arrived/" + sys.argv[1], Body=sys.stdin.buffer.read())`, crypto.randomUUID()], { input: email });
  look();
}
// The scheduler does this every minute.
const look = () => execFileSync('./target/debug/recordant', ['mail:take']);

(async () => {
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

  /** Asks again until it is there: a page of settings does not refresh by itself. */
  const until = async (p, where, what) => {
    for (let n = 0; n < 60; n += 1) {
      await go(p, where);
      if (await what().count() > 0) return;
      await p.waitForTimeout(500);
    }
    throw new Error(`never there: ${what()}`);
  };

  // 1. Demo makes the address, with the password. Jose works there too.
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT '${JOSE}', 'jose@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT r.company_id, u.id, r.id FROM roles r, users u WHERE r.name = 'Staff' AND u.email = 'jose@acme.test'`);
  const demo = await page();
  await demo.goto(`${base}/login`);
  await demo.fill('#email', 'demo@acme.test'); await demo.fill('#password', password); await demo.click('button[type=submit]');
  await demo.waitForURL('**/mfa/setup'); await withTheApp(demo);
  await demo.fill('#code', totp((await demo.textContent('code')).trim())); await demo.click('button[type=submit]');
  await demo.waitForURL('**/mfa/recovery-codes'); await demo.check('#saved'); await demo.click('button[type=submit]');
  await demo.waitForURL('**/inbox'); await demo.waitForLoadState('networkidle');
  await go(demo, '/company-settings');
  await demo.getByRole('navigation', { name: 'Company settings' }).getByRole('link', { name: 'Scan to email' }).click(); await demo.waitForURL('**/scan-to-email');
  await demo.getByText('None yet. Until you approve one, every email is held.').waitFor();
  await shot(demo, '01-none'); await phone(demo, 'the page with nothing', '02-none-phone');
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0')`);
  await demo.getByRole('button', { name: 'Make an address' }).click();
  await demo.fill('#reentry-password', password); await demo.getByRole('button', { name: 'Continue' }).click();
  const shown = demo.locator('[data-address]');
  const address = (await shown.textContent({ timeout: 10000 })).trim();
  check(/^scan-[a-z0-9]{12}@in\.recordant\.test$/.test(address), 'the address is there');

  // 2. He approves the copier, for Jose's Inbox.
  await demo.getByRole('button', { name: 'Approve a sender' }).click();
  const approving = demo.getByRole('region', { name: 'Approve a sender' });
  await approving.getByRole('button', { name: 'Approve', exact: true }).click();
  await approving.getByText('Enter an email address, such as copier@example.com.').waitFor();
  check(await approving.getByLabel('Email address').evaluate(input => input === document.activeElement), 'the first thing to put right has the focus');
  await shot(demo, '03-approve'); await phone(demo, 'the form', '04-approve-phone');
  await approving.getByLabel('Email address').fill('Copier@delacruz.test');
  await choose(demo, approving, 'Whose Inbox', JOSE);
  await approving.getByRole('button', { name: 'Approve', exact: true }).click();
  await approving.waitFor({ state: 'hidden' });
  await demo.getByText('copier@delacruz.test').waitFor();

  // 3. Its scan is in his Inbox, one nobody approved is not.
  send({ from: 'copier@delacruz.test', to: address, name: 'Scan 001.pdf', words: 'one' });
  send({ from: 'second.floor@delacruz.test', to: address, name: 'Scan 002.pdf', words: 'two' });
  send({ from: 'copier@delacruz.test', to: address, proven: false, name: 'Invoice.pdf', words: 'three' });
  await until(demo, '/scan-to-email', () => demo.locator('[data-held]').nth(1));
  await until(demo, '/scan-to-email', () => demo.getByText(`Sent to the Inbox of ${JOSE}`));
  const held = from => demo.locator('[data-held]').filter({ hasText: from });
  await held('second.floor@delacruz.test').getByText('Nobody approved this sender.').waitFor();
  await held('copier@delacruz.test').getByText(/nothing proves that/).waitFor();
  await shot(demo, '05-held'); await phone(demo, 'what is held', '06-held-phone');
  await go(demo, '/inbox');
  check(await demo.getByText('Scan 001.pdf').count() > 0 && await demo.getByText('Scan 002.pdf').count() === 0, 'only the approved one is in an Inbox');
  await demo.getByRole('link', { name: '2 held emails to decide' }).click(); await demo.waitForURL('**/scan-to-email');

  // 4. He lets the second in and approves it. The other can't be approved.
  await held('second.floor').getByRole('button', { name: 'Let in: second.floor@delacruz.test' }).click();
  const letting = demo.getByRole('region', { name: 'Let this email in' });
  await choose(demo, letting, 'Whose Inbox', JOSE);
  await letting.getByLabel(/^Approve this sender/).check();
  await shot(demo, '07-let-in'); await phone(demo, 'letting one in', '08-let-in-phone');
  await letting.getByRole('button', { name: 'Let in' }).click();
  await demo.getByText('Let in. Its files are in the Inbox once they are checked.').first().waitFor();
  await demo.getByRole('button', { name: 'Remove second.floor@delacruz.test' }).waitFor();
  look();
  await until(demo, '/scan-to-email', () => demo.getByText(/let in by /));
  await held('copier').getByRole('button', { name: /^Let in/ }).click();
  check(await letting.getByLabel(/^Approve this sender/).count() === 0, 'one that is not proven is not offered to be approved');
  await letting.getByRole('button', { name: 'Cancel' }).click();
  await held('copier').getByRole('button', { name: /^Remove/ }).click();
  await shot(demo, '09-remove');
  await held('copier').getByRole('button', { name: 'Remove the email' }).click();
  await demo.getByText('Held emails').waitFor({ state: 'hidden' });
  await shot(demo, '10-after'); await phone(demo, 'the page after', '11-after-phone');

  // 5. Both scans wait to be filed, and say how they came.
  await until(demo, '/inbox', () => demo.locator('ul[aria-label="Inbox items"] li', { hasText: 'Scan 002.pdf' }).getByText('Ready'));
  const item = demo.locator('ul[aria-label="Inbox items"] li', { hasText: 'Scan 002.pdf' });
  await item.getByText(/Email · second.floor@delacruz.test/).waitFor();
  await item.getByRole('link').click();
  await demo.locator('form[aria-label="File Scan 002.pdf"]').getByText('It came by email from second.floor@delacruz.test.').waitFor();
  await shot(demo, '12-inbox'); await phone(demo, 'the filing form', '13-inbox-phone');
  await go(demo, '/activity');
  check(await demo.getByText('second.floor@delacruz.test (by email) uploaded Scan 002.pdf').filter({ visible: true }).isVisible(), 'the Activity log says who sent it');
  await shot(demo, '14-activity'); await phone(demo, 'the log', '15-activity-phone');

  // 6. The address is replaced, and then stopped.
  await go(demo, '/scan-to-email');
  await demo.getByRole('button', { name: 'Replace' }).click();
  await shot(demo, '16-replace'); await phone(demo, 'replacing it', '17-replace-phone');
  await demo.getByRole('button', { name: 'Replace the address' }).click();
  await demo.waitForFunction(old => document.querySelector('[data-address]')?.textContent !== old, address);
  await demo.getByRole('button', { name: 'Stop', exact: true }).click();
  await demo.getByRole('button', { name: 'Stop the address' }).click();
  await demo.getByRole('button', { name: 'Make an address' }).waitFor();
  check(await shown.count() === 0, 'there is no address any more');

  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
