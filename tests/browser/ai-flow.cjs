const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of AI help (W14.1, D-259): what the page says before anything
// is sent, Demo turns it on with the password, sees what the company used and
// that the limit is reached, and turns it off. Nothing is sent to anyone.
// Needs the web server on a fresh database with the demo seed, as
// scripts/browser-flows.sh makes it, with AI on.
// Usage: node tests/browser/ai-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-ai-'));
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

(async () => {
  const b = await launch();
  console.log('screenshots in', dir);
  const shot = (p, name) => pictured(p, `${dir}/${name}.png`);
  const wide = p => p.setViewportSize({ width: 1440, height: 900 });
  const phone = async (p, what, name) => {
    await p.setViewportSize({ width: 390, height: 844 }); await noScroll(p, `${what} on a phone`); await shot(p, name); await wide(p);
  };
  const demo = await (await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale })).newPage();

  // 1. As it begins: off, with what would be sent and to whom.
  await demo.goto(`${base}/login`);
  await demo.fill('#email', 'demo@acme.test'); await demo.fill('#password', password); await demo.click('button[type=submit]');
  await demo.waitForURL('**/mfa/setup'); await withTheApp(demo);
  await demo.fill('#code', totp((await demo.textContent('code')).trim())); await demo.click('button[type=submit]');
  await demo.waitForURL('**/mfa/recovery-codes'); await demo.check('#saved'); await demo.click('button[type=submit]');
  await demo.waitForURL('**/inbox'); await demo.waitForLoadState('networkidle');
  await demo.goto(`${base}/company-settings`);
  const settings = demo.getByRole('navigation', { name: 'Company settings' });
  await settings.getByRole('link', { name: 'AI help' }).click(); await demo.waitForURL('**/ai-help');
  check(await settings.getByRole('link', { name: 'AI help' }).getAttribute('aria-current') === 'page', 'the tab shows where this is');
  const told = demo.getByRole('region', { name: 'What is sent, and to whom' });
  await told.getByText('Off', { exact: true }).waitFor();
  await told.getByText(/^Anthropic, a company in the United States/).waitFor();
  await demo.getByText('Nothing was sent to AI yet.').waitFor();
  await shot(demo, '01-off'); await phone(demo, 'the page, off', '02-off-phone');

  // 2. On, with the password.
  sql(`UPDATE sessions SET payload = regexp_replace(payload, 'confirmed_at":[0-9]+', 'confirmed_at":0')`);
  await demo.getByRole('button', { name: 'Turn AI help on' }).click();
  await demo.locator('#reentry-password').waitFor();
  check(sql(`SELECT ai FROM companies WHERE name LIKE 'Dela Cruz%'`) === 'f', 'not before the password');
  await demo.fill('#reentry-password', password); await demo.getByRole('button', { name: 'Continue' }).click();
  await demo.getByText('AI help is on.').waitFor();
  await told.getByText('On', { exact: true }).waitFor();
  check(sql(`SELECT ai FROM companies WHERE name LIKE 'Dela Cruz%'`) === 't', 'it is on');

  // 3. What the company used, and the limit.
  sql(`WITH c AS (SELECT m.company_id, m.user_id, date_trunc('month', now() AT TIME ZONE 'Asia/Manila')::date AS month
                  FROM memberships m JOIN users u ON u.id = m.user_id WHERE u.email = 'demo@acme.test')
       INSERT INTO ai_months (company_id, month, nanos, reached_at) SELECT company_id, month, 9990000000, now() FROM c`);
  sql(`ALTER TABLE ai_calls DISABLE TRIGGER ai_calls_when_allowed`);
  sql(`INSERT INTO ai_calls (company_id, id, asked_by, feature, month, state, nanos, input_tokens, output_tokens)
       SELECT m.company_id, lpad(n::text, 26, '0'), m.user_id, CASE WHEN n % 3 = 0 THEN 'facts' ELSE 'details' END,
              (date_trunc('month', now() AT TIME ZONE 'Asia/Manila') - make_interval(months => n % 2))::date, 'answered', 110000000, 1000, 100
       FROM memberships m JOIN users u ON u.id = m.user_id, generate_series(1, 90) n WHERE u.email = 'demo@acme.test'`);
  sql(`ALTER TABLE ai_calls ENABLE TRIGGER ai_calls_when_allowed`);
  await demo.reload();
  await demo.getByText('The limit for this month is reached.', { exact: false }).waitFor();
  const used = demo.getByRole('region', { name: 'What it used' });
  check(await used.getByRole('row').count() === 5, 'two months, for two things');
  await used.getByRole('row', { name: / Details 30 US\$3\.30$/ }).first().waitFor();
  await shot(demo, '03-used'); await phone(demo, 'what was used', '04-used-phone');

  // 4. Off again, at once.
  await demo.getByRole('button', { name: 'Turn AI help off' }).click();
  await demo.getByText('AI help is off. Nothing is sent any more.').waitFor();
  check(sql(`SELECT ai FROM companies WHERE name LIKE 'Dela Cruz%'`) === 'f', 'it is off');

  // 5. The Activity log says who did it, and the page is there in Filipino.
  await demo.goto(`${base}/activity`);
  await demo.getByText('turned AI help on for the company').first().waitFor();
  await demo.getByText('turned AI help off for the company').first().waitFor();
  await demo.goto(`${base}/account`);
  await demo.getByRole('button', { name: 'Filipino' }).click();
  await demo.locator('html[lang="fil"]').waitFor();
  await demo.goto(`${base}/ai-help`);
  await demo.getByRole('button', { name: 'I-on ang tulong ng AI' }).waitFor();
  await phone(demo, 'the page in Filipino', '05-filipino-phone');

  await b.close();
})().catch(error => { console.error(error); process.exit(1); });
