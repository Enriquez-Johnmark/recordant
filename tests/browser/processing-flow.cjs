// W3.5 (D-189): the web server and the scan worker stand apart. Each is
// stopped in turn while the other goes on, and the worker runs with its own
// login and none of the web server's secrets.
const { launch, withTheApp } = require('./support/browser.cjs');
const crypto = require('crypto');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { execFileSync, spawn } = require('child_process');
const { pictured } = require('./support/accessible.cjs');
const dir = process.argv[2] || fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-shots-'));
const files = fs.mkdtempSync(path.join(os.tmpdir(), 'recordant-files-'));
const root = path.join(__dirname, '../..');
const { WEB_PID_FILE, WORKER_PID_FILE, WEB_LOG, WORKER_LOG, DATABASE_URL } = process.env;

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
const pause = ms => new Promise(done => setTimeout(done, ms));
async function until(what, ask) {
  for (let tries = 0; tries < 120; tries++) {
    if (await ask()) return;
    await pause(250);
  }
  throw new Error(`failed: waited 30 s until ${what}`);
}

const running = file => { try { process.kill(Number(fs.readFileSync(file, 'utf8')), 0); return true; } catch { return false; } };
async function stop(file, what) {
  if (!running(file)) throw new Error(`failed: ${what} was not running`);
  process.kill(Number(fs.readFileSync(file, 'utf8')));
  await until(`${what} has stopped`, () => !running(file));
  console.log(`${what} stopped`);
}
// Left running for scripts/browser-flows.sh, which ends it by its file.
function start(file, log, command, args) {
  const said = fs.openSync(log, 'a');
  const started = spawn(path.join(root, command), args, { cwd: root, detached: true, stdio: ['ignore', said, said] });
  started.unref();
  fs.writeFileSync(file, String(started.pid));
}
const asked = sql => execFileSync('psql', ['-XAt', DATABASE_URL, '-c', sql], { encoding: 'utf8' }).trim();
const answers = () => fetch('http://127.0.0.1:8000/login').then(answer => answer.ok, () => false);

(async () => {
  // What the worker was given: read from the running program itself.
  const given = fs.readFileSync(`/proc/${fs.readFileSync(WORKER_PID_FILE, 'utf8').trim()}/environ`, 'utf8').split('\0').filter(Boolean);
  const names = given.map(one => one.split('=')[0]);
  for (const secret of ['APP_KEY', 'APP_PREVIOUS_KEYS', 'RESEND_API_KEY', 'MAIL_MAILER', 'SESSION_DRIVER']) {
    if (names.includes(secret)) throw new Error(`failed: the worker was given ${secret}`);
  }
  if (!names.includes('ORIGINALS_SECRET_ACCESS_KEY')) throw new Error('failed: that is not the worker');
  await until('the worker is signed in to the database', () => asked("SELECT count(*) FROM pg_stat_activity WHERE usename = 'recordant_worker'") !== '0');
  console.log('the worker runs as recordant_worker, with', names.length, 'settings and no web secret');

  const b = await launch({ expected: /Failed to load resource|recordant-quarantine/ });
  const p = await b.newPage({ viewport: { width: 1360, height: 860 } });
  await p.goto('http://127.0.0.1:8000/login');
  await p.fill('#email', 'demo@acme.test'); await p.fill('#password', 'correct horse battery');
  await p.click('button[type=submit]'); await p.waitForURL('**/mfa/setup');
  await withTheApp(p);
  const secret = (await p.textContent('code')).trim();
  await p.fill('#code', totp(secret)); await p.click('button[type=submit]');
  await p.waitForURL('**/mfa/recovery-codes'); await p.check('#saved'); await p.click('button[type=submit]');
  await p.waitForURL('**/inbox');

  // Without the worker: people sign in, look around and send files, which wait.
  await stop(WORKER_PID_FILE, 'the worker');
  const file = path.join(files, 'Lease_2026.pdf');
  fs.writeFileSync(file, Buffer.concat([Buffer.from('%PDF-1.7\n'), Buffer.alloc(200000, 'x')]));
  await p.setInputFiles('[data-testid=upload-input]', file);
  const row = p.locator('li', { hasText: 'Lease_2026.pdf' });
  await row.getByText('Security check').waitFor({ timeout: 30000 });
  await p.goto('http://127.0.0.1:8000/folders'); await p.getByRole('heading', { level: 1 }).waitFor();
  await p.goto('http://127.0.0.1:8000/inbox'); await row.getByText('Security check').waitFor();
  if (asked('SELECT status FROM uploads') !== 'quarantined') throw new Error('failed: the file was checked with no worker');
  await pictured(p, `${dir}/without-the-worker.png`, { fullPage: false });
  console.log('without the worker the site goes on, and the file waits');

  // Without the web server: the file that waited is checked all the same.
  await p.goto('about:blank');
  await stop(WEB_PID_FILE, 'the web server');
  if (await answers()) throw new Error('failed: the web server still answers');
  start(WORKER_PID_FILE, WORKER_LOG, 'scripts/worker.sh', []);
  await until('the file is checked', () => asked('SELECT status FROM uploads') === 'clean');
  if (await answers()) throw new Error('failed: the web server came back by itself');
  console.log('without the web server the worker goes on, and the file is checked');

  start(WEB_PID_FILE, WEB_LOG, 'target/debug/recordant', ['serve']);
  await until('the web server answers', answers);
  // Under the attacks (scripts/attack.sh) a proxy stands between: it may
  // still hold the connection of the server that stopped, and say 502 once.
  await until('the page opens again', async () => (await p.goto('http://127.0.0.1:8000/inbox')).ok());
  await p.getByText('Lease_2026.pdf').first().waitFor();
  await pictured(p, `${dir}/both-again.png`, { fullPage: false });
  await b.close();
})().catch(e => { console.error('failed:', e.message); process.exit(1); });
