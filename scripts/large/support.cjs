// What the scripts of the large database share (Q5, D-174, D-176).
const { execFile, execFileSync } = require('child_process');
const crypto = require('crypto');
const { promisify } = require('util');

const base = `http://127.0.0.1:${process.env.LARGE_WEB_PORT}`;
const ask = (query) => execFileSync(process.env.LARGE_PSQL, [process.env.LARGE_ADMIN, '-X', '-q', '-At', '-v', 'ON_ERROR_STOP=1', '-c', query]).toString().trim();
/** The same, for what others must meet on its way. */
const later = (query) => promisify(execFile)(process.env.LARGE_PSQL, [process.env.LARGE_ADMIN, '-X', '-q', '-At', '-v', 'ON_ERROR_STOP=1', '-c', query]);
/** The id scripts/large/data.sql gave record `n` of a kind. */
const id = (kind, n, company = 1) => `01KC${kind}${String(company * 1e9 + n).padStart(20, '0')}`;

function totp(secret) {
  const bits = [...secret].map((c) => 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'.indexOf(c).toString(2).padStart(5, '0')).join('');
  const key = Buffer.from(bits.match(/.{8}/g).map((byte) => parseInt(byte, 2)));
  const counter = Buffer.alloc(8);
  counter.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30000)));
  const hash = crypto.createHmac('sha1', key).update(counter).digest();
  return String((hash.readUInt32BE(hash[19] & 15) & 0x7fffffff) % 1e6).padStart(6, '0');
}

async function signIn(browser, email) {
  const page = await (await browser.newContext()).newPage();
  await page.goto(`${base}/login`);
  await page.fill('#email', email);
  await page.fill('#password', 'correct horse battery');
  await page.click('button[type=submit]');
  await page.waitForURL('**/mfa/setup');
  await page.getByRole('button', { name: 'Use an authenticator app instead' }).click();
  await page.fill('#code', totp((await page.textContent('code')).trim()));
  await page.click('button[type=submit]');
  await page.waitForURL('**/mfa/recovery-codes');
  await page.check('#saved');
  await page.click('button[type=submit]');
  await page.waitForURL((url) => ['/inbox', '/portal'].some((start) => url.pathname.startsWith(start)));
  return page.context();
}

module.exports = { ask, base, id, later, signIn };
