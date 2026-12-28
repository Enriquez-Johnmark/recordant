const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
// Browser check of uploads that go on by themselves (W3.2, D-191). The demo
// admin sends a file of 1 GB over a slow connection, goes to another page,
// where a panel shows it, and loses the connection halfway: it says that it
// waits, goes on when the connection is back, sends no part twice that had
// arrived, and is the same file once it is checked. One a byte larger is
// refused before anything is sent. One can be stopped, and storage drops what
// it had. On a phone the button is as wide as the page, and a photo of an
// iPhone (HEIC) arrives in the Inbox as it is. axe finds no serious issue.
// Only Chromium can slow a connection down; the others send 60 MB.
// Needs the web server and the scan worker on a fresh database with the demo
// seed. Usage: node tests/browser/uploads-flow.cjs <screenshot-dir>
const { execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { noScroll, pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-uploads-'));
fs.mkdirSync(dir, { recursive: true });
const scale = Number(process.env.SCALE || 1);
const base = 'http://127.0.0.1:8000';
const db = process.env.DATABASE_URL || 'postgres://recordant:recordant@127.0.0.1/recordant';
const password = 'correct horse battery';
const MB = 1024 * 1024;
const slow = (process.env.BROWSER || 'chromium') === 'chromium';
const SIZE = slow ? 1024 * MB : 60 * MB;
const SPEED = 40 * MB;
const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-large-'));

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

/** A PDF by its first bytes, of `size` bytes, each part of it different, and its SHA-256. */
function made(name, size) {
  const file = path.join(files, name);
  const out = fs.openSync(file, 'w');
  const hash = crypto.createHash('sha256');
  const block = crypto.randomBytes(MB);
  for (let at = 0; at < size; at += block.length) {
    block.writeBigUInt64BE(BigInt(at), 16);
    if (at === 0) block.write('%PDF-1.7\n', 0);
    const piece = block.subarray(0, Math.min(block.length, size - at));
    fs.writeSync(out, piece); hash.update(piece);
  }
  fs.closeSync(out);
  return { file, sha256: hash.digest('hex') };
}

(async () => {
  const b = await launch({ expected: /Failed to load resource|recordant-quarantine|ERR_INTERNET_DISCONNECTED|Load failed|access control/ });
  const context = await b.newContext({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: scale });
  const p = await context.newPage();
  const shot = (page, name) => pictured(page, `${dir}/${name}.png`, { fullPage: false });
  await signIn(p, 'demo@acme.test');

  // The connection: how fast it is, and whether there is one.
  const wire = slow ? await context.newCDPSession(p) : null;
  let there = true;
  let goOn = () => {};
  if (!wire) {
    // These send all of it before anything could be interrupted, so the last
    // two thirds wait here until the connection is lost.
    const lost = new Promise((resolve) => { goOn = resolve; });
    await p.route((url) => /recordant-quarantine/.test(url.href) && Number(url.searchParams.get('partNumber')) > SIZE / (5 * MB) / 3, async (route) => {
      await lost;
      await (there ? route.continue() : route.abort('internetdisconnected'));
    });
  }
  const connection = async (offline) => {
    there = !offline;
    if (!wire) { await context.setOffline(offline); if (offline) goOn(); return; }
    await wire.send('Network.emulateNetworkConditions', { offline, latency: 20, downloadThroughput: SPEED, uploadThroughput: SPEED });
  };
  const arrived = [];
  p.on('response', (response) => {
    if (response.request().method() === 'PUT' && response.ok()) arrived.push(Number(new URL(response.url()).searchParams.get('partNumber')));
  });

  // Too large by one byte: refused, and nothing sent.
  const over = path.join(files, 'All drawings.pdf');
  fs.writeFileSync(over, '%PDF-1.7\n'); fs.truncateSync(over, 1024 * MB + 1);
  await p.setInputFiles('[data-testid=upload-input]', over);
  await p.getByText('This file is too large. A file can be up to 1 GB.').waitFor();
  check(arrived.length === 0 && sql('SELECT count(*) FROM uploads') === '0', 'a file over 1 GB is refused before anything is sent');
  await shot(p, '01-too-large');
  await p.getByRole('button', { name: 'Put away: All drawings.pdf' }).click();
  check(await p.getByText('All drawings.pdf').count() === 0, 'and can be put away');

  const large = made('Tower drawings.pdf', SIZE);
  await connection(false);
  let began = Date.now();
  await p.setInputFiles('[data-testid=upload-input]', large.file);
  await p.getByRole('button', { name: 'Stop: Tower drawings.pdf' }).waitFor();
  await shot(p, '02-sending');
  const parts = Number(sql('SELECT ceil(size_bytes::numeric / part_size) FROM uploads'));

  // It goes on while they look at something else.
  await p.getByRole('link', { name: 'Folders', exact: true }).click(); await p.waitForURL('**/folders*');
  const panel = p.getByRole('region', { name: 'Uploads' });
  await panel.getByText(/Sending 1 file/).waitFor();
  await panel.getByRole('button', { expanded: false }).click();
  await shot(p, '03-panel');
  for (let turn = 0; turn < 600 && arrived.length < parts / 4; turn += 1) await p.waitForTimeout(100);
  check(arrived.length >= parts / 4, `it goes on from page to page (${arrived.length} of ${parts} parts)`);

  await connection(true);
  await panel.getByText(/Waiting for the connection · \d+%/).waitFor({ timeout: 15000 });
  await shot(p, '04-waiting');
  const before = arrived.length;
  await p.waitForTimeout(3000);
  check(arrived.length === before, 'without a connection nothing is sent');
  await connection(false);
  await panel.getByText('Sent', { exact: true }).waitFor({ timeout: 180000 });
  console.log(`${SIZE / MB} MB in ${Math.round((Date.now() - began) / 1000)} s, with the drop`);
  const twice = arrived.filter((part, at) => arrived.indexOf(part) !== at);
  // Of the three on their way at the drop, one may have arrived unheard.
  check(twice.length === 0 && arrived.length >= parts - 3, `no part that had arrived was sent again (${arrived.length} of ${parts} heard of)`);
  check(sql("SELECT count(*) FROM uploads WHERE filename = 'Tower drawings.pdf'") === '1', 'as one upload');

  began = Date.now();
  await panel.getByRole('link', { name: 'Open the Inbox' }).click(); await p.waitForURL('**/inbox');
  const row = p.getByRole('list', { name: 'Inbox items' }).locator('li', { hasText: 'Tower drawings.pdf' });
  await row.getByText('Ready').waitFor({ timeout: 200000 });
  console.log(`checked in ${Math.round((Date.now() - began) / 1000)} s`);
  check(sql("SELECT sha256 || ' ' || size_bytes FROM original_files WHERE filename = 'Tower drawings.pdf'") === `${large.sha256} ${SIZE}`, 'and it is the same file, byte for byte');

  // Another item is chosen just before a file arrives, and its answer, which
  // knows nothing of the file, comes while the page asks what arrived. That
  // cancels the question; the file is shown all the same.
  const seen = {}; const until = Object.fromEntries(['chosen', 'asked', 'answer'].map((what) => [what, new Promise((resolve) => { seen[what] = resolve; })]));
  let first = true;
  const hold = async (route) => {
    if (!route.request().headers()['x-inertia-partial-data']) {
      const response = await route.fetch(); seen.chosen(); await until.answer; await route.fulfill({ response });
    } else if (first) { first = false; seen.asked(); } else await route.continue();
  };
  await p.route('**/inbox*', hold);
  await row.getByRole('link').click(); await until.chosen;
  await p.setInputFiles('[data-testid=upload-input]', made('Late.pdf', MB).file); await until.asked;
  seen.answer(); await p.waitForURL('**/inbox?item=*');
  await p.getByRole('list', { name: 'Inbox items' }).locator('li', { hasText: 'Late.pdf' }).getByText('Ready', { exact: true }).waitFor({ timeout: 20000 });
  console.log('ok: what arrived is shown when another item is chosen just then');
  await p.unroute('**/inbox*', hold);

  // Stopped: storage and the database forget it.
  const stopped = made('Wrong file.pdf', 40 * MB);
  await p.route(/recordant-quarantine.*partNumber=5/, () => {});
  await p.setInputFiles('[data-testid=upload-input]', stopped.file);
  await p.waitForResponse((response) => response.request().method() === 'PUT' && response.ok());
  const dropped = p.waitForResponse((response) => response.request().method() === 'DELETE');
  await p.getByRole('button', { name: 'Stop: Wrong file.pdf' }).click();
  await dropped;
  await p.getByText('Wrong file.pdf').first().waitFor({ state: 'detached' });
  check(sql("SELECT count(*) FROM uploads WHERE filename = 'Wrong file.pdf'") === '0', 'one that is stopped is gone');
  const signedIn = await context.storageState();
  await context.close();

  // On a phone.
  const phone = await b.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: scale, hasTouch: true, storageState: signedIn });
  const m = await phone.newPage();
  await m.goto(`${base}/inbox`); await m.waitForLoadState('networkidle');
  const button = m.getByRole('button', { name: 'Upload files' });
  const { width, height } = await button.boundingBox();
  check(width > 300 && height >= 44, `the button is large on a phone (${Math.round(width)} × ${Math.round(height)})`);
  check(await m.locator('[data-testid=upload-input]').getAttribute('accept') === null, 'and leaves the phone to say which files there are');
  await noScroll(m, 'the Inbox on a phone');
  await shot(m, '05-phone');
  await m.setInputFiles('[data-testid=upload-input]', path.join(__dirname, '../files/formats/photo.heic'));
  await m.locator('li', { hasText: 'photo.heic' }).getByText('Ready').waitFor({ timeout: 30000 });
  const photo = crypto.createHash('sha256').update(fs.readFileSync(path.join(__dirname, '../files/formats/photo.heic'))).digest('hex');
  check(sql("SELECT media_type || ' ' || sha256 FROM original_files WHERE filename = 'photo.heic'") === `image/heif ${photo}`, 'a HEIC photo reaches the Inbox as it is');
  await shot(m, '06-phone-photo');
  await b.close();
  console.log('all checks passed');
})().catch((e) => { console.error(e); process.exitCode = 1; }).finally(() => { fs.rmSync(files, { recursive: true, force: true }); process.exit(); });
