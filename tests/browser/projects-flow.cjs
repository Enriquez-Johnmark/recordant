const { chromium } = require('playwright');
const crypto = require('crypto');
// Browser check of Projects (W6.2, D-164): Jose, Staff, adds one with the
// keyboard alone, choosing its Contact by part of the name, puts right what
// the form refuses, closes it with today suggested as its end, and is told
// when someone else saved first. Vera, a Viewer, sees it with no way to
// change it. The demo admin calls Projects Matters, and every page does;
// filters the list by status; deletes one and restores it with another
// code. axe runs on every page, and a phone shows them all without
// scrolling sideways. Needs the web server on a
// fresh database with the demo seed; the check adds Jose, Vera, Finance and
// two Contacts with `psql`.
// Usage: node tests/browser/projects-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { accessible, reach } = require('./support/accessible.cjs');
const { slowly } = require('./support/slowly.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-projects-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const company = '01KC0000000000000000DEM001';
const finance = '01KC00000000000000000FDM01';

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
  for (const [name, email, role] of [['Jose Reyes', 'jose@acme.test', 'Staff'], ['Vera Cruz', 'vera@acme.test', 'Viewer']]) {
    sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
         SELECT '${name}', '${email}', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test' ON CONFLICT DO NOTHING`);
    sql(`INSERT INTO memberships (company_id, user_id, role_id)
         SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = '${role}'
         WHERE u.email = '${email}' ON CONFLICT DO NOTHING`);
  }
  sql(`INSERT INTO folders (company_id, id, name) VALUES ('${company}', '${finance}', 'Finance')`);
  sql(`INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
       SELECT '${company}', '01KC00000000000000000GRM1' || CASE name WHEN 'Staff' THEN 1 ELSE 2 END, '${finance}', id,
              CASE name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
       FROM roles WHERE company_id = '${company}' AND name IN ('Staff', 'Viewer')`);

  const browser = await chromium.launch();
  const problems = [];
  const open = async (viewport) => {
    const context = await browser.newContext({ viewport, deviceScaleFactor: scale });
    const page = await context.newPage();
    page.on('pageerror', (error) => problems.push(String(error)));
    page.on('console', (message) => { if (message.type() === 'error' && !/status of (403|422)/.test(message.text())) problems.push(message.text()); });
    return page;
  };
  const shot = (page, name) => page.screenshot({ path: path.join(dir, `${name}.png`), fullPage: true });
  const noScroll = async (page, what) => check(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), `${what} does not scroll sideways`);
  const desktop = { width: 1440, height: 900 };

  sql(`INSERT INTO contacts (company_id, id, name, kind, created_by)
       SELECT '${company}', '01KC0000000000000000CNT00' || n, name, 'organisation', (SELECT id FROM users WHERE email = 'demo@acme.test')
       FROM (VALUES (1, 'Santos Hardware'), (2, 'Santos Realty')) AS c (n, name)`);

  // Jose, Staff, adds the first one with the keyboard alone.
  const jose = await open(desktop);
  await signIn(jose, 'jose@acme.test');
  await jose.getByRole('link', { name: 'Projects' }).click();
  await jose.getByRole('heading', { name: 'No Projects yet' }).waitFor();
  check(await jose.getByRole('button', { name: 'Change the word' }).count() === 0, 'the word is not Staff’s to change');
  await accessible(jose, 'the empty page');
  await reach(jose, jose.getByRole('button', { name: 'New Project' }), 'New Project');
  await jose.keyboard.press('Enter');
  await jose.waitForFunction(() => document.activeElement?.id === 'project-name');
  check(true, 'focus starts in the name');
  await jose.keyboard.type('Store fit-out');
  await jose.keyboard.press('Tab'); await jose.keyboard.type('2026-014');
  await jose.keyboard.press('Tab');
  await jose.keyboard.type('nobody');
  await jose.getByText('No Contact has this in its name.').waitFor();
  await reach(jose, jose.getByRole('button', { name: 'Add Project' }), 'Add Project');
  await slowly(jose, async () => {
    await jose.keyboard.press('Enter');
    await jose.getByText('Choose a Contact from the list, or leave this empty.').waitFor();
    await jose.waitForFunction(() => document.activeElement?.id === 'project-contact');
  });
  check(true, 'what is no Contact is refused, never dropped, and focus goes there');
  await accessible(jose, 'the form with its error');
  await shot(jose, '01-form-error');
  await jose.keyboard.press('Control+A'); await jose.keyboard.type('sant');
  await jose.waitForFunction(() => document.querySelectorAll('datalist option').length === 2);
  check(await jose.locator('datalist option').allTextContents().then((names) => names.join()) === 'Santos Hardware,Santos Realty', 'part of a name lists the Contacts that have it');
  await jose.keyboard.type('os hardware');
  await reach(jose, jose.locator('#project-starts'), 'Start date');
  await jose.keyboard.type('01052026');
  await reach(jose, jose.getByRole('button', { name: 'Add Project' }), 'Add Project');
  await jose.keyboard.press('Enter');
  await jose.getByRole('heading', { name: 'Store fit-out', level: 1 }).waitFor();
  await jose.getByText('Added.').waitFor();
  await jose.getByRole('link', { name: 'Santos Hardware' }).waitFor();
  await jose.getByText('Jan 5, 2026', { exact: true }).waitFor();
  await jose.locator('#activity-entries').getByText('added it').waitFor();
  await accessible(jose, 'a Project');
  await shot(jose, '02-project');
  const fitOut = new URL(jose.url()).pathname;

  // Another with its code is refused by name; the same name is a warning.
  await jose.getByRole('link', { name: 'Back to Projects' }).click();
  await jose.getByRole('button', { name: 'New Project' }).click();
  await jose.locator('#project-name').fill('Store fit-out');
  await jose.locator('#project-code').fill('2026-014');
  await jose.locator('#project-contact').fill('Santos Hardware');
  await jose.waitForFunction(() => document.querySelectorAll('datalist option').length === 1);
  await jose.getByRole('button', { name: 'Add Project' }).click();
  await jose.getByText('“Store fit-out” already has this code.').waitFor();
  await jose.locator('#project-code').fill('');
  await jose.getByRole('button', { name: 'Add Project' }).click();
  await jose.getByText('“Store fit-out” is already there for Santos Hardware. Nothing was saved yet.').waitFor();
  check(true, 'one like it is a warning');
  await shot(jose, '03-warning');
  await jose.locator('#project-name').fill('Store fit-out, phase 2');
  await jose.getByRole('button', { name: 'Add Project' }).click();
  await jose.getByRole('heading', { name: 'Store fit-out, phase 2', level: 1 }).waitFor();

  // Closing suggests today; an older page is refused, then starts again.
  await jose.goto(`${base}${fitOut}`);
  await jose.getByRole('button', { name: 'Edit' }).click();
  check(await jose.locator('#project-contact').inputValue() === 'Santos Hardware', 'the form names its Contact');
  await jose.getByRole('radio', { name: 'Closed' }).check();
  const today = await jose.locator('#project-ends').inputValue();
  check(/^\d{4}-\d{2}-\d{2}$/.test(today), 'closing suggests today as the end date');
  await jose.getByRole('radio', { name: 'On hold' }).check();
  check(await jose.locator('#project-ends').inputValue() === '', 'choosing another status takes it back');
  await jose.getByRole('radio', { name: 'Closed' }).check();
  await shot(jose, '04-closing');
  sql(`UPDATE projects SET code = '2026-015', revision = revision + 1 WHERE company_id = '${company}' AND code = '2026-014'`);
  await jose.getByRole('button', { name: 'Save Project' }).click();
  await jose.getByText('Someone changed “Store fit-out” while you were editing, so nothing was saved.').waitFor();
  await jose.getByRole('button', { name: 'Start again from what is there now' }).click();
  await jose.waitForFunction(() => document.querySelector('#project-code')?.value === '2026-015');
  await jose.getByRole('radio', { name: 'Closed' }).check();
  await jose.getByRole('button', { name: 'Save Project' }).click();
  await jose.getByText('Saved.').waitFor();
  await jose.locator('#activity-entries').getByText('changed it').waitFor();
  check(true, 'the change is in its history');

  // Vera, a Viewer, only looks.
  const vera = await open(desktop);
  await signIn(vera, 'vera@acme.test');
  await vera.goto(`${base}${fitOut}`);
  await vera.getByRole('heading', { name: 'Store fit-out', level: 1 }).waitFor();
  check(await vera.getByRole('main').getByRole('button').count() === 0, 'Vera has nothing to change it with');
  check(await vera.locator('#activity-entries').count() === 0, 'Vera sees no history');
  await accessible(vera, 'a Project for a Viewer');
  await shot(vera, '05-viewer');

  // The admin calls them Matters.
  const demo = await open(desktop);
  await signIn(demo, 'demo@acme.test');
  await demo.goto(`${base}/projects`);
  await demo.getByRole('button', { name: 'Change the word' }).click();
  await demo.getByRole('radio', { name: 'Your own word' }).check();
  await demo.locator('#word-one').fill('matter');
  await demo.getByRole('button', { name: 'Save word' }).click();
  await demo.getByText('Enter the word, such as Matters.').waitFor();
  await accessible(demo, 'the word form with its error');
  await shot(demo, '06-word');
  await demo.getByRole('radio', { name: 'Matter', exact: false }).first().check();
  await demo.getByRole('button', { name: 'Save word' }).click();
  await demo.getByText('They are now called Matters everywhere.').waitFor();
  await demo.getByRole('heading', { name: 'Matters', level: 1 }).waitFor();
  check(await demo.getByRole('link', { name: 'Matters', exact: true }).isVisible(), 'the sidebar says Matters');
  check(!/Project/.test(await demo.locator('body').innerText()), 'nothing on the page says Project');
  await vera.reload();
  await vera.getByRole('link', { name: 'Back to Matters' }).waitFor();
  check(true, 'Vera’s pages say it too');

  // The list opens on those not closed.
  await demo.getByText('1 Matter', { exact: true }).waitFor();
  await demo.getByRole('link', { name: 'All', exact: true }).click();
  await demo.getByText('2 Matters', { exact: true }).waitFor();
  check(new URL(demo.url()).search === '?status=all', 'what is asked for is in the address');
  await accessible(demo, 'the list');
  await shot(demo, '07-list');
  await demo.getByLabel('Name, code or Contact').fill('2026-015');
  await demo.getByRole('button', { name: 'Search' }).click();
  await demo.getByText('1 Matter', { exact: true }).waitFor();
  await demo.locator('table').getByRole('link', { name: 'Santos Hardware' }).click();
  await demo.getByRole('heading', { name: 'Santos Hardware', level: 1 }).waitFor();
  check((await demo.getByRole('region', { name: 'Matters' }).getByRole('listitem').allTextContents()).join().startsWith('Store fit-out, phase 2'), 'the Contact lists its Matters, the closed one last');
  await accessible(demo, 'its Contact');
  await shot(demo, '08-contact');

  // She deletes one; its code is taken, so it comes back with another.
  await demo.goto(`${base}${fitOut}`);
  await demo.getByRole('button', { name: 'Delete' }).click();
  await demo.waitForFunction(() => document.activeElement?.textContent === 'Delete Matter');
  await demo.keyboard.press('Enter');
  await demo.getByText('“Store fit-out” deleted.').waitFor();
  sql(`UPDATE projects SET code = '2026-015' WHERE company_id = '${company}' AND name = 'Store fit-out, phase 2'`);
  await demo.getByRole('link', { name: 'Deleted Matters' }).click();
  await demo.getByRole('button', { name: 'Restore Store fit-out' }).click();
  await demo.getByText('“Store fit-out, phase 2” already has this code.').waitFor();
  await demo.waitForFunction(() => document.activeElement?.id.startsWith('code-'));
  await accessible(demo, 'restoring with another code');
  await shot(demo, '09-deleted');
  await demo.keyboard.type('2026-016');
  await demo.keyboard.press('Enter');
  await demo.getByText('“Store fit-out” restored.').waitFor();
  await demo.goto(`${base}/activity?kind=projects`);
  await demo.getByText('changed what Projects are called from Projects to Matters').first().waitFor();
  await accessible(demo, 'the Activity page');
  await shot(demo, '10-activity');

  // Everything again on a phone.
  await demo.setViewportSize({ width: 390, height: 844 });
  for (const [name, url] of [['11-phone-list', '/projects?status=all'], ['12-phone-project', fitOut], ['13-phone-form', fitOut], ['14-phone-deleted', '/projects/deleted'], ['15-phone-word', '/projects']]) {
    await demo.goto(`${base}${url}`); await demo.waitForLoadState('networkidle');
    if (name === '13-phone-form') { await demo.getByRole('button', { name: 'Edit' }).click(); await demo.locator('#project-name').waitFor(); }
    if (name === '15-phone-word') { await demo.getByRole('button', { name: 'Change the word' }).click(); await demo.getByRole('radio', { name: 'Your own word' }).check(); }
    await noScroll(demo, name); await accessible(demo, name); await shot(demo, name);
  }
  check(problems.length === 0, `no errors in the browser${problems.length ? `: ${problems.join(' | ')}` : ''}`);
  await browser.close();
  console.log(`screenshots in ${dir}`);
})().catch((error) => { console.error(error); process.exit(1); });
