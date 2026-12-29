const { launch, settle, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of industry packs (W13.1, D-238): Maria of our staff builds
// one and publishes it with her password; Demo sees all it adds, leaves one
// type out, and switches it on; Demo renames a type, Maria publishes a second
// version, Demo takes what is new and keeps the name; then switches it off.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/packs-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-packs-'));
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

(async () => {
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
  const field = (p, id) => p.locator(`[id="${id}"]`);
  const types = () => sql(`SELECT string_agg(name, ',' ORDER BY name) FROM document_types WHERE company_id = '${company}' AND id IN (SELECT document_type_id FROM pack_parts)`);

  // 1. Maria builds one.
  const maria = await signIn('ops@recordant.test', '/console');
  await maria.getByRole('link', { name: 'Industry packs' }).click(); await maria.waitForURL('**/console/packs');
  await maria.getByText('No packs yet.').waitFor();
  await maria.getByRole('button', { name: 'New pack' }).click();
  await maria.getByLabel('Name', { exact: true }).fill('Accounting and bookkeeping firms');
  await maria.getByRole('button', { name: 'Start pack' }).click();
  await maria.getByText('Pack started. No company sees it before it is published.').waitFor();
  await shot(maria, '01-builder-empty');
  await field(maria, 'about').fill('For firms that keep the books of others: engagement letters, working papers, and a Folder for clients.');
  await field(maria, 'one').fill('Engagement'); await field(maria, 'many').fill('Engagements');
  await maria.getByRole('button', { name: 'Add a type' }).click();
  await field(maria, 'types.0.name').fill('Engagement Letter');
  await field(maria, 'types.0.aliases').fill('EL, Proposal letter');
  await field(maria, 'types.0.expires').check();
  await maria.getByRole('button', { name: 'Add a field' }).click();
  await field(maria, 'types.0.fields.0.label').fill('Service');
  await field(maria, 'types.0.fields.0.kind').click(); await maria.getByRole('option', { name: 'Choice' }).click();
  await maria.getByRole('button', { name: 'Add a usual Fact' }).click();
  await field(maria, 'types.0.facts.0.name').fill('Monthly fee');
  await field(maria, 'types.0.facts.0.kind').click(); await maria.getByRole('option', { name: 'Amount' }).click();
  await field(maria, 'types.0.keep_years').fill('10');
  // A choice without choices, and years counted from no day.
  await maria.getByRole('button', { name: 'Save draft' }).click();
  await maria.getByText('The draft was not saved. Put right what is marked above.').waitFor();
  await shot(maria, '02-builder-wrong');
  await phone(maria); await shot(maria, '03-builder-wrong-phone'); await noScroll(maria, 'the builder'); await wide(maria);
  await field(maria, 'types.0.fields.0.options').fill('Audit\nBookkeeping\nTax');
  await field(maria, 'types.0.keep_from').click(); await maria.getByRole('option', { name: /expiry date/i }).click();
  await field(maria, 'types.0.keep_source').fill('An example for this check, no law');
  await maria.getByRole('button', { name: 'Add a type' }).click();
  await field(maria, 'types.1.name').fill('Working Paper');
  await maria.getByRole('button', { name: 'Add a Folder' }).click();
  await field(maria, 'folders.0.name').fill('Clients of the firm');
  await maria.getByRole('button', { name: 'Add one inside' }).click();
  await field(maria, 'folders.0.inside.0.name').fill('Permanent file');
  await maria.getByRole('button', { name: 'Save draft' }).click();
  await maria.getByText('Draft saved. Companies see it once it is published.').waitFor();

  // Demo is told nothing of it yet.
  const demo = await signIn('demo@acme.test', '/inbox');
  await demo.goto(`${base}/document-types`);
  await demo.getByRole('link', { name: 'Industry packs' }).click(); await demo.waitForURL('**/packs');
  await demo.getByText(/^There are no packs yet\./).waitFor();
  await shot(demo, '04-no-packs');

  const publish = async (n, first) => {
    await maria.getByRole('button', { name: `Publish version ${n}` }).click();
    if (first) {
      await maria.locator('#reentry-password').waitFor(); await settle(maria);
      await maria.fill('#reentry-password', password); await maria.keyboard.press('Enter');
    }
    await maria.getByText(`Version ${n} is published.`).waitFor();
  };
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0') WHERE payload LIKE '%confirmed_at":%'`);
  await publish(1, true);
  await shot(maria, '05-builder-published');
  await maria.goto(`${base}/console/packs`); await maria.getByText('Version 1', { exact: true }).waitFor();
  await shot(maria, '06-console-packs');

  // One of ours is where another starts (W13.13).
  await maria.getByRole('button', { name: 'New pack' }).click();
  await maria.locator('#pack-from').click(); await maria.getByRole('option', { name: /^Manufacturing/ }).click();
  await maria.getByText('Leave it empty to keep its own.').waitFor();
  await maria.getByRole('option').first().waitFor({ state: 'detached' });
  await shot(maria, '06a-start-from-ours');
  await maria.getByRole('button', { name: 'Start pack' }).click();
  await maria.getByText('Pack started. No company sees it before it is published.').waitFor();
  await maria.getByRole('button', { name: 'Edit Procedure (SOP)' }).click();
  check(await field(maria, 'types.1.name').inputValue() === 'Procedure (SOP)', 'a pack starts with what we wrote');
  await maria.getByRole('button', { name: 'Save draft' }).click();
  await maria.getByText('Draft saved. Companies see it once it is published.').waitFor();
  await shot(maria, '06b-ours-in-the-builder');
  sql(`DELETE FROM packs WHERE name LIKE 'Manufacturing%'`);
  await maria.goto(`${base}/console/packs`);

  // 2. Demo sees all of it first, and leaves one type out.
  await demo.reload();
  await demo.getByRole('link', { name: 'Accounting and bookkeeping firms' }).click(); await demo.waitForURL('**/packs/*');
  const tick = label => demo.getByRole('checkbox', { name: label, exact: true });
  check(await tick('Engagement Letter').isChecked() && await tick('Clients of the firm').isChecked(), 'what is new is ticked');
  check(!(await demo.getByRole('checkbox', { name: /^Keep for 10 years/ }).isChecked()), 'a retention period is a suggestion, and not ticked');
  await demo.getByText('Usual Facts: Monthly fee').waitFor();
  await shot(demo, '07-offer');
  await phone(demo); await shot(demo, '08-offer-phone'); await noScroll(demo, 'the pack'); await wide(demo);
  await tick('Working Paper').uncheck();
  await tick('Clients of the firm').uncheck();
  check(!(await tick('Permanent file').isChecked()), 'what is inside a Folder goes with it');
  await tick('Permanent file').check();
  check(await tick('Clients of the firm').isChecked(), 'and needs it');
  await demo.getByRole('button', { name: 'Switch on' }).click();
  await demo.getByText(/is switched on\./).waitFor();
  check(types() === 'Engagement Letter', 'only what was ticked is added');
  check(sql(`SELECT count(*) FROM folders f JOIN folders p ON p.id = f.parent_id WHERE f.name = 'Permanent file' AND p.name = 'Clients of the firm'`) === '1', 'the Folders are there, one in the other');
  check(sql(`SELECT project_word FROM companies WHERE id = '${company}'`) === 'Engagement', 'a Project is an Engagement now');
  check(sql(`SELECT count(*) FROM document_types WHERE keep_source LIKE 'An example%'`) === '0', 'no period is set');
  await shot(demo, '09-switched-on');

  const facts = () => sql(`SELECT string_agg(name || ':' || kind || coalesce(':' || unit, ''), ',' ORDER BY name) FROM document_type_facts WHERE company_id = '${company}'`);
  check(facts() === 'Monthly fee:amount', 'the type has its usual Fact');

  // 3. A type is renamed, and a second version adds a field, a usual Fact and a type.
  sql(`UPDATE document_types SET name = 'Client Agreement' WHERE company_id = '${company}' AND name = 'Engagement Letter'`);
  await maria.getByRole('link', { name: 'Accounting and bookkeeping firms' }).click(); await maria.waitForURL('**/console/packs/*');
  await maria.getByRole('button', { name: 'Edit Engagement Letter' }).click();
  await maria.getByRole('button', { name: 'Add a field' }).click();
  await field(maria, 'types.0.fields.1.label').fill('Partner in charge');
  await maria.getByRole('button', { name: 'Add a usual Fact' }).click();
  await field(maria, 'types.0.facts.1.name').fill('Work a month');
  await field(maria, 'types.0.facts.1.kind').click(); await maria.getByRole('option', { name: 'Number' }).click();
  await field(maria, 'types.0.facts.1.unit').fill('hours');
  await settle(maria); await shot(maria, '14-usual-facts');
  await maria.getByRole('button', { name: 'Add a type' }).click();
  await field(maria, 'types.2.name').fill('Management Letter');
  await maria.getByRole('button', { name: 'Save draft' }).click();
  await maria.getByText('Draft saved. Companies see it once it is published.').waitFor();
  await publish(2, false);
  await demo.goto(`${base}/packs`); await demo.getByText('Something new').waitFor();
  await shot(demo, '10-something-new');
  await demo.getByRole('link', { name: 'Accounting and bookkeeping firms' }).click(); await demo.waitForURL('**/packs/*');
  await demo.getByText('You have it, as “Client Agreement”.').waitFor();
  check(await tick('Management Letter').isChecked() && await tick('Add its new fields and usual Facts').isChecked(), 'what is new is ticked');
  check(!(await tick('Working Paper').isChecked()), 'what was left out before is not');
  await shot(demo, '11-update');
  await phone(demo); await shot(demo, '12-update-phone'); await noScroll(demo, 'the update'); await wide(demo);
  await demo.getByRole('button', { name: 'Add what is ticked' }).click();
  await demo.getByText('A newer version came out.').waitFor({ state: 'hidden' });
  check(types() === 'Client Agreement,Management Letter', 'the renamed type keeps its name, and one is added');
  check(sql(`SELECT count(*) FROM document_type_fields f JOIN document_types t ON t.id = f.type_id WHERE t.name = 'Client Agreement' AND f.label = 'Partner in charge'`) === '1', 'and has the new field');
  check(facts() === 'Monthly fee:amount,Work a month:number:hours', 'and the new usual Fact');

  // 4. It is switched off.
  await demo.getByRole('button', { name: 'Switch off' }).click();
  await demo.getByRole('dialog').waitFor(); await settle(demo);
  await shot(demo, '13-switch-off');
  await demo.getByRole('dialog').getByRole('button', { name: 'Switch off' }).click();
  await demo.getByText(/is switched off\./).waitFor();
  check(types() === '', 'its types are gone');
  check(sql(`SELECT count(*) FROM folders WHERE name = 'Permanent file'`) === '1', 'its Folders stay');
  await demo.goto(`${base}/activity`);
  await demo.getByText(/switched off the industry pack “Accounting and bookkeeping firms”/).first().waitFor();

  // 5. Maria stops offering it.
  await maria.getByRole('button', { name: 'Stop offering it' }).click();
  await maria.getByText('The pack is no longer offered. Companies keep what they took.').waitFor();
  await demo.goto(`${base}/packs`);
  await demo.getByText(/^There are no packs yet\./).waitFor();

  if (errs.length) throw new Error(`page errors: ${errs.join('\n')}`);
  await b.close();
  console.log('ok: packs flow');
})().catch(e => { console.error(e); process.exit(1); });
