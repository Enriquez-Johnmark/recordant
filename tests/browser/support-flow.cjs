const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of support access (W9.1, D-234): Maria of our staff asks Demo,
// who lets her into one Folder; she looks around, changes nothing and leaves;
// Demo reads in the Activity log what she opened, and ends the next one while
// she is in. Then an emergency, which a second one of us approves.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/support-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-support-'));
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

const company = '01KC0000000000000000DEM001';
const contracts = '01KC00000000000000000FDS01';

(async () => {
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at, is_staff)
       SELECT 'Ben Ang', 'ben@recordant.test', password, now(), now(), now(), true FROM users WHERE email = 'demo@acme.test'`);
  sql(`INSERT INTO folders (company_id, id, name, restricted) VALUES ('${company}', '${contracts}', 'Contracts', true)`);
  sql(`INSERT INTO contacts (company_id, id, name, kind, created_by)
       SELECT '${company}', '01KC00000000000000000CTS01', 'Santos Hardware', 'organisation', id FROM users WHERE email = 'demo@acme.test'`);

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function signIn(email, lands) {
    const context = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
    const p = await context.newPage();
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
    await p.goto(`${base}/login`);
    await p.fill('#email', email); await p.fill('#password', password);
    await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
    await withTheApp(p);
    await p.fill('#code', totp((await p.textContent('code')).trim())); await p.click('button[type=submit]');
    await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
    await p.waitForURL(`**${lands}`); await p.waitForLoadState('networkidle');
    return p;
  }
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);

  const wide = p => p.setViewportSize({ width: 1440, height: 900 });
  const phone = p => p.setViewportSize({ width: 390, height: 844 });
  const nav = p => p.getByRole('navigation').first();
  const reason = 'A lease shows an error when Demo opens it.';

  // 1. Maria asks.
  const maria = await signIn('ops@recordant.test', '/console');
  await maria.getByRole('link', { name: 'Support access' }).click(); await maria.waitForURL('**/console/support');
  check(await maria.getByText('Nobody has asked.').isVisible(), 'nobody has asked yet');
  await shot(maria, '01-console-none');
  await maria.getByRole('button', { name: 'Ask a company' }).click();
  const form = maria.getByRole('region', { name: 'Ask a company' });
  await form.getByRole('button', { name: 'Ask', exact: true }).click();
  await form.getByText('Choose a company.').waitFor();
  await form.getByLabel('Company', { exact: true }).click();
  await maria.getByRole('option').first().click(); await maria.getByRole('listbox').waitFor({ state: 'hidden' });
  await form.getByLabel('Ticket').fill('T-2041');
  await form.getByLabel('What you need to see, and why').fill(reason);
  await form.getByLabel('For how many hours').fill('3');
  await shot(maria, '02-ask');
  await phone(maria); await noScroll(maria, 'the form to ask'); await shot(maria, '03-ask-phone'); await wide(maria);
  await form.getByRole('button', { name: 'Ask', exact: true }).click();
  await maria.getByText('Asked. The company’s admins got an email.').waitFor();
  check(await maria.getByText('Waiting', { exact: true }).isVisible(), 'it waits for an answer');
  check(await maria.getByRole('button', { name: /^Go in/ }).count() === 0, 'and she cannot go in');
  await maria.goto(`${base}/folders`);
  check((await maria.content()).includes('404'), 'the company’s pages are not there for her');

  // 2. Demo lets her into one Folder.
  const demo = await signIn('demo@acme.test', '/inbox');
  await demo.goto(`${base}/company-settings`);
  await demo.getByRole('link', { name: 'Support access' }).click(); await demo.waitForURL('**/support-access');
  check(await demo.getByText(reason).isVisible(), 'Demo reads who asks, and why');
  await shot(demo, '04-asked');
  await demo.getByRole('button', { name: 'Let in…' }).click();
  const letIn = demo.getByRole('region', { name: 'Let Maria Santos in' });
  await letIn.getByLabel('Contracts').check();
  await letIn.getByLabel('For how many hours').fill('2');
  await shot(demo, '05-let-in');
  await phone(demo); await noScroll(demo, 'letting someone in'); await shot(demo, '06-let-in-phone'); await wide(demo);
  await letIn.getByRole('button', { name: 'Let them in' }).click();
  await demo.getByText('Can look now', { exact: true }).waitFor();
  check(await demo.getByText('Opens: Contracts.').isVisible(), 'the page says what it opens');
  await shot(demo, '07-open');

  // 3. Maria goes in, looks, and changes nothing.
  await maria.goto(`${base}/console/support`);
  await maria.getByRole('button', { name: /^Go in/ }).click(); await maria.waitForURL('**/folders');
  await maria.getByText(/^You’re in .* as support until /).waitFor();
  check((await nav(maria).getByRole('link').allTextContents()).join() === 'Folders,Search,Contacts,Projects', 'only the pages that open are in the menu');
  check(await maria.getByText('Contracts').first().isVisible() && await maria.getByText('General', { exact: true }).count() === 0, 'one Folder, and no word of another');
  await shot(maria, '08-inside');
  await phone(maria); await noScroll(maria, 'a page as support'); await shot(maria, '09-inside-phone'); await wide(maria);
  await nav(maria).getByRole('link', { name: 'Contacts' }).click(); await maria.waitForURL('**/contacts');
  await maria.getByRole('link', { name: 'Santos Hardware' }).click(); await maria.waitForLoadState('networkidle');
  await shot(maria, '10-contact');
  check(await maria.getByRole('button', { name: /edit|delete|ask|attach/i }).count() === 0, 'nothing on a Contact’s page can be changed');
  await maria.goto(`${base}/activity`);
  check((await maria.content()).includes('404'), 'an admin’s page is not there for her');
  await maria.goto(`${base}/folders`);
  await maria.getByRole('button', { name: 'Leave' }).click(); await maria.waitForURL('**/console/support');
  await shot(maria, '11-left');

  // 4. Demo reads what she opened, and ends it while she is in.
  await demo.goto(`${base}/activity`);
  check(await demo.getByText(/Recordant Support – Maria Santos/).locator('visible=true').first().isVisible(), 'the Activity log names her');
  check(await demo.getByText('opened the page of a Contact as support').first().isVisible(), 'and says what she opened');
  await shot(demo, '12-log');
  await maria.getByRole('button', { name: /^Go in/ }).click(); await maria.waitForURL('**/folders');
  await demo.goto(`${base}/support-access`);
  await demo.getByRole('button', { name: 'End access' }).click();
  await demo.getByText('Access ended.').waitFor();
  await nav(maria).getByRole('link', { name: 'Search' }).click(); await maria.waitForURL('**/console/support');
  check(await maria.getByText('Your access to that company is over.').isVisible(), 'her next page is her own, and says that it is over');
  await shot(maria, '13-over');

  // 5. An emergency takes a second one of us.
  await maria.getByRole('button', { name: 'Ask a company' }).click();
  await form.getByLabel('Company', { exact: true }).click();
  await maria.getByRole('option').first().click(); await maria.getByRole('listbox').waitFor({ state: 'hidden' });
  await form.getByLabel('Ticket').fill('T-2042');
  await form.getByLabel('What you need to see, and why').fill('Nobody of the company can sign in.');
  await form.getByLabel(/^A second one of our staff/).check();
  await shot(maria, '14-emergency');
  await form.getByRole('button', { name: 'Ask', exact: true }).click();
  await maria.getByText('Someone else of our staff has to approve this now.').waitFor();
  check(await maria.getByRole('button', { name: /^Approve/ }).count() === 0, 'she cannot approve her own');
  const ben = await signIn('ben@recordant.test', '/console');
  await ben.goto(`${base}/console/support`);
  await ben.getByRole('button', { name: /^Approve for 1 hour/ }).click();
  await ben.getByText('Approved for one hour. The company’s admins got an email.').waitFor();
  await shot(ben, '15-approved');
  await demo.goto(`${base}/support-access`);
  check(await demo.getByText(/^Let in by Ben Ang of our staff, without an admin, until /).isVisible(), 'Demo sees it, and can end it');
  await shot(demo, '16-emergency');

  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
