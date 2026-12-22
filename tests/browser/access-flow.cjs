const { chromium } = require('playwright');
const crypto = require('crypto');
// Browser check of "Why can I open this?" and "Everyone who can open it"
// (W2.9, D-154): Jose, Staff, who also manages Finance through a grant of his
// own, opens the first by keyboard and reads both ways in; the second names
// each role and each person, and how they get in. Vera, a Viewer, reads why
// but gets no list of people, and sees nothing of the Restricted Folder in
// Finance: not its name, not its Document, not in the count. Both panels are
// checked on a phone. Run by hand, like folder-flow.cjs (see README). Needs
// the web server on a fresh database with the demo seed; the check adds
// Jose, Vera, Finance and what is in it with `psql`.
// Usage: node tests/browser/access-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-access-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const finance = '01KC00000000000000000FDK11';
const payroll = '01KC00000000000000000FDK12';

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
  await p.getByRole('button', { name: 'Use an authenticator app instead' }).click();
  const secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox'); await p.waitForLoadState('networkidle');
}

(async () => {
  // Finance: Viewer may view, Staff contribute, Jose manage; two Documents,
  // and a Restricted Folder with a third.
  for (const [name, email, role] of [['Jose Reyes', 'jose@acme.test', 'Staff'], ['Vera Cruz', 'vera@acme.test', 'Viewer']]) {
    sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
         SELECT '${name}', '${email}', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'
         ON CONFLICT DO NOTHING`);
    sql(`INSERT INTO memberships (company_id, user_id, role_id)
         SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = '${role}'
         WHERE u.email = '${email}' ON CONFLICT DO NOTHING`);
  }
  sql(`INSERT INTO folders (company_id, id, parent_id, name, restricted) VALUES
       ('${company}', '${finance}', NULL, 'Finance', false),
       ('${company}', '${payroll}', '${finance}', 'Payroll', true)
       ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRK1' || CASE name WHEN 'Staff' THEN 1 ELSE 2 END, '${finance}', id,
              CASE name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
       FROM roles WHERE company_id = '${company}' AND name IN ('Staff', 'Viewer') ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
       SELECT '${company}', '01KC00000000000000000GRK13', '${finance}', id, 'manage' FROM users
       WHERE email = 'jose@acme.test' ON CONFLICT DO NOTHING`);
  [['Invoice 1', finance], ['Invoice 2', finance], ['Salaries', payroll]].forEach(([title, folder], i) =>
    sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
         SELECT '${company}', '01KC00000000000000000DCK1${i}', '${title}', u.id, 'filed', '${folder}', now(), t.id
         FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract'
         WHERE u.email = 'demo@acme.test' ON CONFLICT DO NOTHING`));

  const b = await chromium.launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function page(width = 1440, height = 900) {
    const context = await b.newContext({ viewport: { width, height }, deviceScaleFactor: scale });
    const p = await context.newPage();
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
    return p;
  }
  const shot = (p, name) => p.screenshot({ path: `${dir}/${name}.png`, fullPage: true });
  const open = async p => { await p.goto(`${base}/folders?folder=${finance}&tab=access`); await p.waitForLoadState('networkidle'); };
  const why = p => p.getByText('Why can I open this?', { exact: true });
  const everyone = p => p.getByRole('region', { name: 'Everyone who can open it' });

  // 1. Jose reaches "Why can I open this?" with Tab and opens it with Enter.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  await open(jose);
  const own = jose.getByText('Finance gives you Manage.', { exact: true });
  const role = jose.getByText('Finance gives the Staff role Contribute.', { exact: true });
  check(!(await own.isVisible()), 'the panel starts folded shut');
  let reached = false;
  for (let i = 0; i < 60 && !reached; i++) {
    await jose.keyboard.press('Tab');
    reached = await jose.evaluate(() => document.activeElement?.tagName === 'SUMMARY');
  }
  check(reached, 'Tab reaches it');
  await shot(jose, '01-focus');
  await jose.keyboard.press('Enter');
  check(await own.isVisible() && await role.isVisible(), 'Enter opens it, with both ways in');
  check(await jose.getByText('The highest level counts.', { exact: true }).isVisible(), 'and which one counts');

  // 2. He manages Finance, so he sees everyone who can open it, and how.
  const roles = everyone(jose).getByRole('list', { name: 'Roles that can open it' }).getByRole('listitem');
  const people = everyone(jose).getByRole('list', { name: 'People who can open it' }).getByRole('listitem');
  check((await roles.allTextContents()).join('|') === 'Admin1 memberManage|Staff1 memberContribute|Viewer1 memberView', 'each role, its members and its level');
  const listed = await people.allTextContents();
  check(listed.length === 3 && listed[0].startsWith('Demo User') && listed[0].includes('Admin role: Manage'), 'the admin no list names is there');
  check(listed[1].startsWith('Jose Reyes') && listed[1].includes('On the list with Manage · Staff role: Contribute'), 'Jose, with both ways he gets in');
  check(listed[2].startsWith('Vera Cruz') && listed[2].includes('Viewer role: View'), 'and Vera, last, with View');
  await shot(jose, '02-everyone');

  // 3. Vera reads why, gets no list of people, and no hint of Payroll.
  const vera = await page();
  await signIn(vera, 'vera@acme.test');
  await open(vera);
  await why(vera).click();
  check(await vera.getByText('Finance gives the Viewer role View.', { exact: true }).isVisible(), 'Vera reads why she can open it');
  check(await everyone(vera).count() === 0, 'and gets no list of people');
  const html = await vera.content();
  check(!/Payroll|Salaries|jose@acme\.test/.test(html), 'nothing on her page, seen or not, names Payroll, its Document or Jose');
  check(await vera.getByRole('navigation', { name: 'Folders' }).getByRole('link', { name: /^Finance\D*2\b/ }).count() === 1, 'the count is the 2 she can open');
  await shot(vera, '03-viewer');

  // 4. On a phone both panels fit.
  const phone = await page(390, 844);
  await phone.context().addCookies(await jose.context().cookies());
  await open(phone);
  await why(phone).click();
  check(await everyone(phone).isVisible(), 'both panels show on a phone');
  check(!(await phone.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)), 'the page does not scroll sideways on a phone');
  await shot(phone, '04-phone');

  console.log('page errors:', JSON.stringify(errs));
  check(errs.length === 0, 'no page errors');
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
