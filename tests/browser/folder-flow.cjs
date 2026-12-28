const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of Folders (W2.7, D-151): a company admin opens the Folders
// page from the sidebar, creates a Folder, gives a role access, marks a
// Folder Restricted after typing the password again, moves a Folder, is told
// a Folder that is not empty cannot be deleted and a name is taken, and
// deletes an empty one. A Staff member sees only what they can open, at
// their level, and no access list where they do not manage. The page is
// checked on a phone too.
// Needs the web server on a fresh database with the demo seed (README); the
// check adds Folders, a colleague and filed Documents with `psql`.
// Usage: node tests/browser/folder-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-folders-'));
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

(async () => {
  // Folders as a company might have them: Contracts for Staff, with Leases
  // following it and Payroll Restricted inside it, managed by Jose.
  sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
       SELECT 'Jose Reyes', 'jose@acme.test', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test'
       ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO memberships (company_id, user_id, role_id)
       SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = 'Staff'
       WHERE u.email = 'jose@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO folders (company_id, id, parent_id, name, restricted) VALUES
       ('${company}', '01KC00000000000000000FDC01', NULL, 'Contracts', false),
       ('${company}', '01KC00000000000000000FDC02', '01KC00000000000000000FDC01', 'Leases', false),
       ('${company}', '01KC00000000000000000FDC03', '01KC00000000000000000FDC01', 'Payroll', true)
       ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRC01', '01KC00000000000000000FDC01', id, 'contribute' FROM roles
       WHERE company_id = '${company}' AND name = 'Staff' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
       SELECT '${company}', '01KC00000000000000000GRC02', '01KC00000000000000000FDC03', id, 'manage' FROM users
       WHERE email = 'jose@acme.test' ON CONFLICT DO NOTHING`);
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
       SELECT '${company}', d.id, d.title, u.id, 'filed', '01KC00000000000000000FDC01', now(), t.id
       FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract', (VALUES ('01KC00000000000000000DCC01', 'Office lease 2026'), ('01KC00000000000000000DCC02', 'Supply agreement')) AS d (id, title)
       WHERE u.email = 'demo@acme.test' ON CONFLICT DO NOTHING`);

  const b = await launch();
  console.log('screenshots in', dir);
  const errs = [];
  async function page() {
    const context = await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
    const p = await context.newPage();
    p.on('pageerror', e => errs.push(e.message));
    p.on('console', m => m.type() === 'error' && !/status of 4\d\d/.test(m.text()) && errs.push(m.text()));
    return p;
  }
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);
  const tree = p => p.getByRole('navigation', { name: 'Folders' });
  const status = async (p, text) => { await p.locator('output').getByText(text, { exact: false }).waitFor(); };

  // 1. The admin opens Folders from the sidebar: General is chosen first.
  const p = await page();
  await signIn(p, 'demo@acme.test');
  await p.getByRole('link', { name: 'Folders' }).click(); await p.waitForURL('**/folders');
  check(await p.getByRole('link', { name: 'Folders' }).getAttribute('aria-current') === 'page', 'Folders is the current section');
  check(await p.getByRole('heading', { name: 'Contracts', level: 2 }).count() === 1, 'the first Folder by name is open');
  check(await tree(p).getByRole('link').count() === 4, 'the tree lists all four Folders');
  await shot(p, '01-folders');

  // 2. Contracts: who can open it, and what it holds.
  check(await p.getByRole('paragraph').filter({ hasText: /^2 Documents$/ }).isVisible(), 'the Documents filed in it are counted');
  await p.getByRole('link', { name: 'Access and settings' }).click(); await p.waitForURL('**&tab=access');
  check(await p.getByRole('heading', { name: 'Who can open it', exact: true }).isVisible(), 'an admin sees who can open it');
  check(await p.getByRole('button', { name: 'Remove Staff' }).isVisible(), 'Staff are on its list');

  // 3. A new Folder at the top starts with no one on its list.
  await p.getByRole('button', { name: 'New Folder', exact: true }).click();
  check(await p.evaluate(() => document.activeElement?.id) === 'folder-name', 'the name field has focus');
  await p.fill('#folder-name', 'Taxes'); await p.getByRole('button', { name: 'Create Folder' }).click();
  await status(p, 'Folder “Taxes” created.');
  check(await p.getByRole('heading', { name: 'Taxes', level: 2 }).isVisible(), 'the new Folder is open');
  check(await p.getByText('No one is on the list yet').isVisible(), 'its list is empty');
  await shot(p, '02-created');

  // 4. Give Viewers access: signing in a moment ago counts as typing the password.
  await p.locator('#grantee').click(); await p.getByRole('option', { name: 'Viewer' }).click();
  // Ten minutes after the last one, a form asks for the password and then sends itself.
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await p.getByRole('button', { name: 'Give access' }).click();
  await p.fill('#reentry-password', password); await p.keyboard.press('Enter');
  await status(p, 'Access saved.');
  // The page is read again once the password's dialog has gone.
  await p.getByRole('button', { name: 'Remove Viewer' }).waitFor(); console.log('ok: Viewers are on the list');
  await shot(p, '03-access-given');

  // 5. Mark Leases Restricted ten minutes later: the password is asked for again.
  const aged = sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%' RETURNING id`);
  check(aged.length > 0, "the session's re-entry is aged");
  await tree(p).getByRole('link', { name: /^Leases/ }).click();
  await p.getByRole('heading', { name: 'Leases', level: 2 }).waitFor();
  check(await p.getByText('It follows Contracts', { exact: false }).first().isVisible(), 'Leases follows Contracts');
  await p.getByRole('button', { name: 'Mark Restricted' }).click();
  await p.getByRole('group').getByRole('button', { name: 'Mark Restricted' }).click();
  await p.getByRole('heading', { name: 'Enter your password to continue' }).waitFor(); await p.waitForTimeout(400);
  check(await p.evaluate(() => document.activeElement?.id) === 'reentry-password', 'the password is asked for, with focus in its field');
  await shot(p, '04-reentry');
  await p.fill('#reentry-password', password); await p.getByRole('button', { name: 'Continue' }).click();
  await status(p, 'Folder marked Restricted.');
  check(await p.getByText('Restricted', { exact: true }).first().isVisible(), 'Leases is marked Restricted');
  await p.getByRole('button', { name: 'Remove Staff' }).waitFor();
  check(await p.getByRole('button', { name: 'Remove Staff' }).isVisible(), 'its own list starts as a copy');
  await shot(p, '05-restricted');

  // 6. Move Taxes into Contracts: it follows Contracts from then on.
  await tree(p).getByRole('link', { name: /^Taxes/ }).click();
  await p.getByRole('heading', { name: 'Taxes', level: 2 }).waitFor();
  await p.getByRole('button', { name: 'Move', exact: true }).click();
  await p.locator('#move-to').click(); await p.getByRole('option', { name: 'Contracts', exact: true }).click();
  await p.getByRole('button', { name: 'Move Folder' }).click();
  await status(p, 'Folder moved.');
  check(await p.getByText('In Contracts', { exact: true }).isVisible(), 'Taxes is inside Contracts');
  check(await p.getByText('It follows Contracts', { exact: false }).first().isVisible(), 'and follows its list');
  await shot(p, '06-moved');

  // 7. A taken name, then a Folder that is not empty, are explained.
  await tree(p).getByRole('link', { name: /^Contracts/ }).click();
  await p.getByRole('heading', { name: 'Contracts', level: 2 }).waitFor();
  await p.getByRole('button', { name: 'New Folder inside' }).click();
  await p.fill('#folder-name', 'payroll'); await p.getByRole('button', { name: 'Create Folder' }).click();
  await p.getByText('There is already a Folder of that name here.').waitFor();
  await shot(p, '07-name-taken');
  await p.getByRole('button', { name: 'Cancel', exact: true }).click();
  await p.getByRole('button', { name: 'Delete', exact: true }).click();
  check(await p.getByText('Only an empty Folder can be deleted. Move what is in it first; what is in Trash counts too.').isVisible(), 'a Folder that holds something cannot be deleted');
  await p.getByRole('button', { name: 'Keep it' }).click();

  // 8. Taxes is empty: it can go.
  await tree(p).getByRole('link', { name: /^Taxes/ }).click();
  await p.getByRole('heading', { name: 'Taxes', level: 2 }).waitFor();
  await p.getByRole('button', { name: 'Delete', exact: true }).click();
  await p.getByRole('button', { name: 'Delete Folder' }).click();
  await status(p, 'Folder deleted.');
  check(await tree(p).getByRole('link', { name: /^Taxes/ }).count() === 0, 'Taxes is gone');
  await shot(p, '08-deleted');

  // 9. Jose, Staff, manages only Payroll: he sees what he can open, at his level.
  const jose = await page();
  await signIn(jose, 'jose@acme.test');
  await jose.goto(`${base}/folders?tab=access`); await jose.waitForLoadState('networkidle');
  check(await jose.getByRole('button', { name: 'New Folder', exact: true }).count() === 0, 'only admins create at the top');
  check(await tree(jose).getByRole('link', { name: /^Leases/ }).count() === 1, 'Leases, Restricted with a copy of Staff, is his to open');
  check(await jose.getByText('You can open this Folder and file Documents into it.').isVisible(), 'his level in Contracts is in words');
  check(await jose.getByRole('heading', { name: 'Who can open it', exact: true }).count() === 0, 'he sees no list where he does not manage');
  await shot(jose, '09-staff');
  await tree(jose).getByRole('link', { name: /^Payroll/ }).click();
  await jose.getByRole('heading', { name: 'Payroll', level: 2 }).waitFor();
  check(await jose.getByRole('heading', { name: 'Who can open it', exact: true }).isVisible(), 'where he manages, he sees the list');
  check(await jose.getByText('Only someone who manages Contracts can stop restricting it.').isVisible(), 'lifting the restriction is not offered to him');
  await shot(jose, '10-staff-manages');

  // 10. On a phone the tree folds into a button and nothing scrolls sideways.
  const phone = p;
  await phone.setViewportSize({ width: 390, height: 844 });
  await phone.goto(`${base}/folders`); await phone.waitForLoadState('networkidle');
  const wide = await phone.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
  check(!wide, 'the page does not scroll sideways on a phone');
  const button = phone.getByRole('main').getByRole('button', { name: 'Folders', exact: true });
  check(await button.getAttribute('aria-expanded') === 'false' && !(await tree(phone).isVisible()), 'the tree is folded into a button');
  await button.click();
  check(await tree(phone).getByRole('link', { name: /^Contracts/ }).isVisible(), 'which opens it');
  await shot(phone, '11-phone');

  console.log('page errors:', JSON.stringify(errs));
  check(errs.length === 0, 'no page errors');
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
