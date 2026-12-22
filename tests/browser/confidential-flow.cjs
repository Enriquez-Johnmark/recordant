const { chromium } = require('playwright');
const crypto = require('crypto');
// Browser check of Confidential folders (W2.8, D-152): Jose, Staff, who
// manages Personnel, marks it Confidential after confirming in place. The
// demo admin then no longer finds it among her Folders: she sees it only in
// "Confidential folders you can't open", with its name and who can open it,
// and nothing of what is in it. She adds herself with View, and the email to
// Jose is queued. The closed section is checked on a phone too. Run by hand,
// like folder-flow.cjs (see README). Needs the web server on a fresh database
// with the demo seed; the check adds Jose, Personnel, a Folder inside it and
// a filed Document with `psql`.
// Usage: node tests/browser/confidential-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-confidential-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const personnel = '01KC00000000000000000FDK01';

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
  // Personnel, managed by Jose alone, with a Folder and a Document inside.
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Jose Reyes', 'jose@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'
       ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Staff'
       WHERE u.email = 'jose@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO folders (company_id, id, parent_id, name, restricted) VALUES
       ('${company}', '${personnel}', NULL, 'Personnel', false),
       ('${company}', '01KC00000000000000000FDK02', '${personnel}', 'Cases – R. Lim', false)
       ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
       SELECT '${company}', '01KC00000000000000000GRK01', '${personnel}', id, 'manage' FROM users
       WHERE email = 'jose@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
       SELECT '${company}', '01KC00000000000000000DCK01', 'Employment contract', u.id, 'filed', '${personnel}', now(), t.id
       FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract'
       WHERE u.email = 'jose@acme.test' ON CONFLICT DO NOTHING`);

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
  const tree = p => p.getByRole('navigation', { name: 'Folders' });
  const status = async (p, text) => { await p.locator('output').getByText(text, { exact: false }).waitFor(); };
  const closed = p => p.getByRole('region', { name: 'Confidential folders you can’t open' });

  // 1. Before the mark, the admin manages Personnel like any Folder.
  const admin = await page();
  await signIn(admin, 'demo@acme.test');
  await admin.goto(`${base}/folders?folder=${personnel}&tab=access`); await admin.waitForLoadState('networkidle');
  check(await admin.getByRole('heading', { name: 'Personnel', level: 2 }).isVisible(), 'the admin opens Personnel before it is marked');
  check(await closed(admin).count() === 0, 'and has no closed Folders');

  // 2. Jose marks it Confidential, confirming in place.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  await jose.goto(`${base}/folders?folder=${personnel}&tab=access`); await jose.waitForLoadState('networkidle');
  await jose.getByRole('button', { name: 'Mark Confidential' }).click();
  check(await jose.getByText('Company admins who are not on its list lose sight of what is in it at once.', { exact: false }).isVisible(), 'the effect is spelled out before it is confirmed');
  await shot(jose, '01-confirm');
  await jose.getByRole('group').getByRole('button', { name: 'Mark Confidential' }).click();
  await status(jose, 'Folder marked Confidential.');
  check(await jose.getByText('Confidential', { exact: true }).first().isVisible(), 'Personnel carries the Confidential mark');
  check(await jose.getByRole('button', { name: 'Stop marking Confidential' }).isVisible(), 'and can be unmarked by him');
  check(await tree(jose).getByRole('link', { name: /^Cases/ }).count() === 1, 'he still sees the Folder inside');
  await shot(jose, '02-marked');

  // 3. The admin no longer finds it: only its name and list, in its own section.
  await admin.goto(`${base}/folders?folder=${personnel}&tab=access`); await admin.waitForLoadState('networkidle');
  check(await tree(admin).getByRole('link', { name: /^Personnel/ }).count() === 0, 'Personnel is not among her Folders');
  check(await tree(admin).getByRole('link', { name: /^Cases/ }).count() === 0, 'nor the Folder inside it');
  check(await closed(admin).getByRole('heading', { name: 'Personnel', level: 3 }).isVisible(), 'it is listed as a closed Folder');
  check(await closed(admin).getByText('Jose Reyes').isVisible(), 'with who can open it');
  const body = await admin.textContent('body');
  check(!body.includes('Employment contract') && !body.includes('Cases'), 'nothing of what is inside shows');
  await shot(admin, '03-closed');

  // 4. On a phone the closed section fits.
  const phone = await page(390, 844);
  await phone.context().addCookies(await admin.context().cookies());
  await phone.goto(`${base}/folders?tab=access`); await phone.waitForLoadState('networkidle');
  check(await closed(phone).isVisible(), 'the closed section shows on a phone');
  check(!(await phone.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)), 'the page does not scroll sideways on a phone');
  await shot(phone, '04-phone');

  // 5. She adds herself with View: recorded, and Jose's email is queued.
  const queuedBefore = Number(sql(`SELECT count(*) FROM jobs`));
  await closed(admin).getByRole('button', { name: 'Add myself to Personnel' }).click();
  check(await admin.getByText('Jose Reyes will be told by email.', { exact: false }).isVisible(), 'who will be told is named');
  await shot(admin, '05-add-myself');
  await admin.getByRole('button', { name: 'Add myself', exact: true }).click();
  await status(admin, 'You were added to the Confidential folder.');
  check(await admin.getByRole('heading', { name: 'Personnel', level: 2 }).isVisible(), 'Personnel opens for her now');
  check(await admin.getByText('You can open this Folder and the Documents in it.').isVisible(), 'at View');
  check(await closed(admin).count() === 0, 'and it has left the closed section');
  check(Number(sql(`SELECT count(*) FROM jobs`)) > queuedBefore, 'the email to Jose is queued');
  check(sql(`SELECT count(*) FROM activity_log WHERE action = 'folder.admin_added_themselves'`) === '1', 'the Activity log records it');
  await shot(admin, '06-added');

  console.log('page errors:', JSON.stringify(errs));
  check(errs.length === 0, 'no page errors');
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
