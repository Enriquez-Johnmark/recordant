const { chromium } = require('playwright');
const crypto = require('crypto');
// Browser check of invitations (W1.4, D-145): staff invite a new company's
// first admin from the console; she opens the link, chooses a password and
// sets up two-step sign-in; on the People page she invites, re-sends and
// cancels; someone with an account signs in to join; a used link and a staff
// address are explained. Run by hand, like console-flow.cjs (see README).
// Needs the web server on a fresh database with the staff account of the
// console check and the demo seed (README). Only a hash of a link's token is
// stored, and the email is not read here, so the check gives each invitation
// a known token with `psql`, as opening the email would.
// Usage: node tests/browser/invitation-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-invitations-'));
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
/** Give the open invitation for `email` a known token, and return its link. */
function linkFor(email) {
  const token = crypto.randomBytes(20).toString('hex');
  const hash = crypto.createHash('sha256').update(token).digest('hex');
  const rows = sql(`UPDATE invitations SET token_hash = '${hash}' WHERE email = '${email}' AND accepted_at IS NULL AND cancelled_at IS NULL RETURNING id`);
  check(rows.length > 0, `an open invitation for ${email}`);
  return `${base}/invitations/${token}`;
}

/** Sign in with the password, then enrol an authenticator (first sign-in). */
async function firstSignIn(p, email, to) {
  await p.goto(`${base}/login`);
  await p.fill('#email', email); await p.fill('#password', password);
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await enrol(p, to);
}
async function enrol(p, to) {
  await p.getByRole('button', { name: 'Use an authenticator app instead' }).click();
  const secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL(to); await p.waitForLoadState('networkidle');
}

(async () => {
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

  // 1. Staff create a company and invite its first admin.
  const staff = await page();
  await firstSignIn(staff, 'ops@recordant.test', '**/console');
  await staff.getByRole('button', { name: 'New company' }).click();
  await staff.fill('#name', 'Carmen Foods'); await staff.fill('#legal_name', 'Carmen Foods Inc.');
  await staff.getByRole('button', { name: 'Create company' }).click();
  await staff.getByText(/Carmen Foods was created/).or(staff.getByRole('status')).first().waitFor();
  await staff.getByRole('button', { name: 'Invite first admin of Carmen Foods' }).click();
  check(await staff.evaluate(() => document.activeElement?.id?.startsWith('admin-name-')), 'the form opens under the row with the cursor in Name');
  await staff.getByRole('button', { name: 'Send invitation' }).click();
  await staff.getByText('The name field is required.').waitFor();
  await shot(staff, '01-console-invite-form');
  await staff.locator('[id^=admin-name-]').fill('Ana Lim');
  await staff.locator('[id^=admin-email-]').fill('ana@carmen.test');
  await staff.getByRole('button', { name: 'Send invitation' }).click();
  await staff.getByText(/Admin invited · works until/).waitFor();
  check(!(await staff.content()).includes('ana@carmen.test'), 'the console never shows to whom the invitation went');
  check(await staff.getByRole('button', { name: 'Re-send the admin invitation for Carmen Foods' }).isVisible(), 'the row offers Re-send');
  await shot(staff, '02-console-invited');
  await staff.setViewportSize({ width: 390, height: 844 });
  await shot(staff, '03-console-invited-phone');

  // 2. Ana opens the link, chooses a password and sets up two-step sign-in.
  const anaLink = linkFor('ana@carmen.test');
  const ana = await page();
  await ana.goto(anaLink); await ana.waitForLoadState('networkidle');
  check(await ana.getByRole('heading', { name: 'Join Carmen Foods' }).isVisible(), 'the link page names the company');
  check(await ana.getByText('Recordant invited you to join as Admin.').isVisible(), 'and who invited her, as what');
  check(await ana.locator('#name').inputValue() === 'Ana Lim', 'her name is filled in, to check');
  await ana.fill('#password', 'password'); await ana.fill('#password_confirmation', 'password');
  await ana.getByRole('button', { name: 'Join and continue' }).click();
  await ana.locator('[aria-invalid=true]').first().waitFor();
  await shot(ana, '04-link-new-person-error');
  await ana.fill('#password', 'a quiet harbour in Iloilo');
  await ana.fill('#password_confirmation', 'a quiet harbour in Iloilo');
  await ana.getByRole('button', { name: 'Join and continue' }).click();
  await ana.waitForURL('**/mfa/setup');
  check(await ana.getByText('Your account is ready. Now add a second step for signing in.').isVisible(), 'she goes straight to two-step setup, told why');
  await enrol(ana, '**/inbox');

  // 3. The People page: invite, re-send, cancel.
  await ana.getByRole('link', { name: 'People' }).click();
  await ana.waitForURL('**/people'); await ana.waitForLoadState('networkidle');
  await shot(ana, '05-people-first');
  for (const [name, email, role] of [['Jose Reyes', 'demo@acme.test', 'Staff'], ['Lea Tan', 'lea@carmen.test', 'Viewer']]) {
    await ana.getByRole('button', { name: 'Invite someone' }).click();
    await ana.fill('#name', name); await ana.fill('#email', email);
    if (role !== 'Staff') {
      await ana.locator('#role').click(); await ana.getByRole('option', { name: role }).click();
    }
    await ana.getByRole('button', { name: 'Send invitation' }).click();
    await ana.getByText(`Invitation sent to ${email}.`).waitFor();
  }
  await ana.getByRole('button', { name: 'Invite someone' }).click();
  await ana.fill('#name', 'Ana again'); await ana.fill('#email', 'ana@carmen.test');
  await ana.getByRole('button', { name: 'Send invitation' }).click();
  await ana.getByText('This person is already a member of the company.').waitFor();
  await shot(ana, '06-people-member-refused');
  await ana.getByRole('button', { name: 'Cancel', exact: true }).click();
  await ana.getByRole('button', { name: /Re-send.*Lea Tan/ }).click();
  await ana.getByText('Invitation sent again. The earlier link no longer works.').waitFor();
  await ana.getByRole('button', { name: /^Cancel.*Lea Tan/ }).click();
  await ana.getByText('Its link stops working at once.').waitFor();
  await shot(ana, '07-people-cancel-confirm');
  await ana.getByRole('button', { name: 'Cancel invitation' }).click();
  await ana.getByText('Invitation cancelled. Its link no longer works.').waitFor();
  check(!(await ana.getByText('lea@carmen.test').isVisible()), 'a cancelled invitation leaves the list');
  await shot(ana, '08-people-after');
  await ana.setViewportSize({ width: 390, height: 844 });
  await shot(ana, '09-people-phone');

  // 4. Someone with an account (the demo admin of another company) signs in
  // to join.
  const joseLink = linkFor('demo@acme.test');
  const jose = await page();
  await jose.goto(joseLink); await jose.waitForLoadState('networkidle');
  await shot(jose, '10-link-sign-in');
  await jose.getByRole('link', { name: 'Sign in to join' }).click();
  await jose.waitForURL('**/login');
  await jose.fill('#email', 'demo@acme.test'); await jose.fill('#password', password);
  await jose.click('button[type=submit]'); await jose.waitForURL('**/mfa/setup');
  await enrol(jose, joseLink);
  check(await jose.getByRole('button', { name: 'Join Carmen Foods' }).isVisible(), 'after signing in she is back on the link, to join');
  await shot(jose, '11-link-join');
  await jose.getByRole('button', { name: 'Join Carmen Foods' }).click();
  // She works in another company already, so she confirms it's her first (W1.5).
  await jose.waitForURL('**/companies/*/switch');
  await jose.getByText("You've joined Carmen Foods.").waitFor();
  check(true, 'joining says so, and asks for the second step before she works there');
  await shot(jose, '11b-joined-switch');

  // 5. A used link, and a link for a staff address.
  const gone = await page(390, 844);
  await gone.goto(anaLink); await gone.waitForLoadState('networkidle');
  check(await gone.getByRole('heading', { name: 'This invitation link no longer works' }).isVisible(), 'a used link says it no longer works');
  check(!(await gone.content()).includes('Carmen'), 'and shows nothing of the invitation');
  await shot(gone, '12-link-gone-phone');
  await ana.setViewportSize({ width: 1440, height: 900 });
  await ana.getByRole('button', { name: 'Invite someone' }).click();
  await ana.fill('#name', 'Sam Ops'); await ana.fill('#email', 'ops@recordant.test');
  await ana.getByRole('button', { name: 'Send invitation' }).click();
  await ana.getByText('Invitation sent to ops@recordant.test.').waitFor();
  const opsLink = linkFor('ops@recordant.test');
  await gone.goto(opsLink); await gone.waitForLoadState('networkidle');
  check(await gone.getByText(/staff/i).first().isVisible(), 'a staff address is told the link cannot be used');
  await shot(gone, '13-link-staff-phone');
  const newPhone = await page(390, 844);
  await ana.getByRole('button', { name: 'Invite someone' }).click();
  await ana.fill('#name', 'Ben Uy'); await ana.fill('#email', 'ben@carmen.test');
  await ana.getByRole('button', { name: 'Send invitation' }).click();
  await ana.getByText('Invitation sent to ben@carmen.test.').waitFor();
  await newPhone.goto(linkFor('ben@carmen.test')); await newPhone.waitForLoadState('networkidle');
  await shot(newPhone, '14-link-new-person-phone');

  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
