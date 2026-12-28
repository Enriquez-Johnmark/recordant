const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of comments (W10.6, D-230): Demo comments on a Document and
// mentions Jose, who reads it from his notifications, and Vera, who only has
// View and is told nothing; what is deleted leaves that it was there.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it.
// Usage: node tests/browser/comments-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured, noScroll } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-comments-'));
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
const folder = '01KC00000000000000000FDN01';
const lease = '01KC00000000000000000DCN01';

(async () => {
  for (const [name, email, role] of [['Jose Reyes', 'jose@acme.test', 'Staff'], ['Vera Cruz', 'vera@acme.test', 'Viewer'], ['Vera Cruz-Lim', 'vera.lim@acme.test', 'Staff']]) {
    sql(`INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
         SELECT '${name}', '${email}', password, now(), now(), now() FROM users WHERE email = 'demo@acme.test' ON CONFLICT DO NOTHING`);
    sql(`INSERT INTO memberships (company_id, user_id, role_id)
         SELECT '${company}', u.id, r.id FROM users u JOIN roles r ON r.company_id = '${company}' AND r.name = '${role}'
         WHERE u.email = '${email}' ON CONFLICT DO NOTHING`);
  }
  sql(`INSERT INTO folders (company_id, id, name, restricted) VALUES ('${company}', '${folder}', 'Leases', true)`);
  for (const [grant, email, level] of [['01KC00000000000000000GRN01', 'jose@acme.test', 'contribute'], ['01KC00000000000000000GRN02', 'vera@acme.test', 'view']])
    sql(`INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
         SELECT '${company}', '${grant}', '${folder}', id, '${level}' FROM users WHERE email = '${email}'`);
  sql(`INSERT INTO documents (company_id, id, title, created_by, status, folder_id, filed_at, document_type_id)
       SELECT '${company}', '${lease}', 'Lease of Unit 3B, ABC Realty', u.id, 'filed', '${folder}', now(), t.id
       FROM users u JOIN document_types t ON t.company_id = '${company}' AND t.preset_key = 'contract' WHERE u.email = 'demo@acme.test'`);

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

  const demo = await signIn('demo@acme.test', '/inbox');
  await demo.goto(`${base}/documents/${lease}`);
  const panel = demo.getByRole('region', { name: 'Comments' });
  const box = panel.getByLabel('Add a comment');
  const names = panel.getByRole('list', { name: 'People to mention' });
  await panel.scrollIntoViewIfNeeded(); await shot(demo, '01-none');
  await box.click(); await demo.keyboard.type('Please check the rent on page 2, @ve');
  check(await names.getByRole('button').count() === 2, 'an @ and two letters offer both Veras');
  await shot(demo, '02-people');
  await phone(demo); await box.scrollIntoViewIfNeeded(); await noScroll(demo, 'the list of people'); await shot(demo, '03-people-phone'); await wide(demo);
  await demo.keyboard.press('ArrowDown'); await demo.keyboard.press('ArrowDown'); await demo.keyboard.press('ArrowUp'); await demo.keyboard.press('Enter');
  check(await box.inputValue() === 'Please check the rent on page 2, @Vera Cruz ', 'the arrow keys and Enter choose one');
  await demo.keyboard.type('and @jo'); await demo.keyboard.press('Enter');
  check((await box.inputValue()).endsWith('@Vera Cruz and @Jose Reyes '), 'Enter takes the first');
  await demo.keyboard.type('or mail ana@re'); check(!await names.isVisible(), 'an email address offers nobody');
  await demo.keyboard.type('alty.test.'); await demo.keyboard.press('Enter'); await demo.keyboard.type('It was 55,000 last year.');
  check(await box.inputValue() === 'Please check the rent on page 2, @Vera Cruz and @Jose Reyes or mail ana@realty.test.\nIt was 55,000 last year.', 'what is typed after a name stays after it');
  await panel.getByRole('button', { name: 'Add comment' }).click();
  await panel.getByText('Comment added. Vera Cruz can’t read the comments on this Document, so nothing was sent.').waitFor();
  check(await box.inputValue() === '', 'the writer is told whom it does not reach');
  await shot(demo, '04-added');

  const jose = await signIn('jose@acme.test', '/inbox');
  await jose.goto(`${base}/notifications`);
  check(await jose.getByText(/^Demo User mentioned you in a comment, /).isVisible(), 'Jose is told that he was mentioned');
  await shot(jose, '05-told');
  await jose.getByRole('link', { name: /^Lease of Unit 3B/ }).click(); await jose.waitForURL(`**/documents/${lease}`);
  const his = jose.getByRole('region', { name: 'Comments' });
  check(await his.getByText('It was 55,000 last year.').isVisible() && await his.getByRole('button', { name: /^Delete the comment/ }).count() === 0, 'he reads it, and cannot delete it');
  await his.getByLabel('Add a comment').fill('It says 58,000 now.'); await his.getByRole('button', { name: 'Add comment' }).click();
  await his.getByText('Comment added.').waitFor();

  const vera = await signIn('vera@acme.test', '/inbox');
  await vera.goto(`${base}/notifications`);
  check(await vera.getByRole('heading', { name: 'Nothing to tell you' }).isVisible(), 'Vera is told nothing');
  await vera.goto(`${base}/documents/${lease}`);
  check(await vera.getByText(/omment/).count() === 0, 'and her page says nothing of comments');

  await demo.reload();
  await panel.getByRole('button', { name: 'Delete the comment by Demo User' }).click();
  await shot(demo, '06-delete');
  await panel.getByRole('button', { name: 'Delete comment' }).click();
  await panel.getByText('Comment deleted', { exact: true }).waitFor();
  check(!await panel.getByText('It was 55,000 last year.').isVisible() && await panel.getByText('It says 58,000 now.').isVisible(), 'its words are gone, and that it was there stays');
  await demo.waitForLoadState('networkidle'); await shot(demo, '07-deleted');
  await phone(demo); await panel.scrollIntoViewIfNeeded(); await noScroll(demo, 'the Document page'); await shot(demo, '08-phone'); await wide(demo);
  await demo.goto(`${base}/activity?about=${lease}`);
  check(await demo.getByText('commented on it').first().isVisible() && await demo.getByText('deleted their comment on it').first().isVisible(), 'the Activity log says who did, and not what');
  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
