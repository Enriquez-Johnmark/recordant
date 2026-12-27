const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of the staff console's Search page (W4.7, D-205): counts of
// two weeks beside the limits of D-064, by company and by day, before the
// first search, within the limits and over one, on a desktop and a phone.
// Needs the demo company (scripts/demo-seed.sql) and one staff account, as
// scripts/browser-flows.sh makes them.
// Usage: node tests/browser/search-counts-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-search-counts-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const sql = text => execFileSync('psql', [db, '-qAtc', text]).toString().trim();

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


(async () => {
  const b = await launch();
  console.log('screenshots in', dir);
  const p = await b.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
  const errs = []; p.on('pageerror', e => errs.push(e.message));
  p.on('console', m => m.type() === 'error' && errs.push(m.text()));
  const shot = name => pictured(p, `${dir}/${name}.png`);

  await p.goto(`${base}/login`);
  await p.fill('#email', 'ops@recordant.test'); await p.fill('#password', 'correct horse battery');
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  const secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/console');

  await p.getByRole('link', { name: 'Search' }).click();
  await p.waitForURL('**/console/search');
  check(await p.getByRole('link', { name: 'Search' }).getAttribute('aria-current') === 'page', 'the current section is marked');
  check(await p.locator('nav [aria-current=page]').count() === 1, 'and no other');
  await p.getByText('Too few searches so far', { exact: false }).waitFor();
  check(await p.getByText('Nobody has searched yet', { exact: false }).isVisible(), 'before the first search the page says what will be here');
  await shot('01-nothing-yet');

  // Two weeks within the limits, up to yesterday in Manila.
  sql(`INSERT INTO search_counts (company_id, day, searches, found_nothing, over_500_ms, over_1500_ms, text_bytes)
       SELECT c.id, (now() AT TIME ZONE 'Asia/Manila')::date - n, 1200 + 7 * n, 61 + n, 34, 3, 734003200 + 1048576 * (15 - n)
       FROM companies c, generate_series(0, 14) n`);
  await p.reload();
  await p.getByText('PostgreSQL does well enough', { exact: false }).waitFor();
  const limits = p.getByRole('region', { name: 'Limits', exact: true });
  check(await limits.getByText('Within', { exact: true }).count() === 3, 'every limit is said to be kept');
  check(await limits.getByRole('row', { name: /Took over 1.5 seconds/ }).getByText('under 1%').count() === 2, 'a few slow searches are not said to be none');
  check(await p.getByRole('region', { name: 'Day by day', exact: true }).getByRole('row').count() === 16, 'today and the 14 days before are listed');
  await shot('02-within');

  sql('UPDATE search_counts SET found_nothing = 180');
  await p.reload();
  await p.getByText('A limit has been passed', { exact: false }).waitFor();
  check(await limits.getByRole('row', { name: /Found nothing/ }).getByText('Over', { exact: true }).isVisible(), 'the limit that was passed is named');
  check(await limits.getByText('Over', { exact: true }).count() === 1, 'and only that one');
  await shot('03-over');

  await p.setViewportSize({ width: 390, height: 844 });
  await p.reload(); await p.waitForLoadState('networkidle');
  const width = await p.evaluate(() => document.documentElement.scrollWidth);
  check(width <= 390, `the page itself does not scroll sideways on a phone (${width}px wide)`);
  check(await p.locator('table').evaluateAll(all => all.every(t => t.scrollWidth <= t.parentElement.clientWidth)), 'and every table fits');
  await shot('04-phone');
  check(errs.length === 0, `no page errors (${errs.join('; ')})`);
  await b.close();
})().catch(e => { console.error(e); process.exit(1); });
