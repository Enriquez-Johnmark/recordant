// Whether how fast Search answers, or what is suggested while someone types
// (W14.8), says that closed Documents hold a word (W4.8, D-056, D-206). Someone in a team searches for a word that is in
// thousands of titles they may not open, and for one that is nowhere, in
// turns: both must be answered in the same time. The first word changes titles
// of the large database.
//
// Called by scripts/large-database.sh on the restored database, after
// at-once.cjs.
const { chromium } = require('playwright');
const { ask, base, id, signIn } = require('./support.cjs');

const TIMES = 25;
/** More than this between the two is a hint: what the network adds hides less. */
const NOISE_MS = 15;
const company = id('CM', 1, 0);
const email = 'person5@large.test';

const middle = (times) => times.toSorted((a, b) => a - b)[Math.floor(times.length / 2)];

(async () => {
  const words = [['basalt', 30], ['obsidian', 3000], ['feldspar', 15000]];
  for (const [word, many] of words) {
    const closed = Number(ask(`BEGIN; SELECT set_config('app.company_id', '${company}', true);
      WITH closed AS (SELECT d.id FROM documents d WHERE d.company_id = '${company}' AND d.status = 'filed' AND d.trashed_at IS NULL
          AND d.folder_id NOT IN (SELECT a.folder_id FROM users u, LATERAL folder_access(u.id) a WHERE u.email = '${email}')
          ORDER BY md5(d.id) LIMIT ${many}),
      changed AS (UPDATE documents d SET title = left(d.title, 100) || ' ${word}' FROM closed WHERE d.id = closed.id RETURNING 1)
      SELECT count(*) FROM changed; COMMIT`).split('\n').at(-1));
    if (closed !== many) throw new Error(`${closed} titles were given "${word}", and not ${many}`);
  }
  ask('VACUUM ANALYZE documents');
  const browser = await chromium.launch();
  const context = await signIn(browser, email);
  const token = decodeURIComponent((await context.cookies()).find((cookie) => cookie.name === 'XSRF-TOKEN').value);
  const took = async (address, text) => {
    const from = performance.now();
    const answer = await context.request.post(`${base}${address}`, { form: { text }, headers: { 'x-xsrf-token': token } });
    const body = (await answer.text()).replaceAll('&quot;', '"');
    const time = performance.now() - from;
    if (answer.status() !== 200 || !(body.includes('"total":0') || body === '[]')) throw new Error(`"${text}" answered ${answer.status()}, or found something`);
    return time;
  };
  const faults = [];
  for (const address of ['/search', '/search/suggestions']) {
    for (const [word, many] of words) {
      const times = { closed: [], nowhere: [] };
      for (let time = 0; time < TIMES; time++) {
        times.closed.push(await took(address, word));
        times.nowhere.push(await took(address, 'zzyzx'));
      }
      const [closed, nowhere] = [middle(times.closed), middle(times.nowhere)];
      console.log(`${address}, a word in ${many} closed titles: ${closed.toFixed(1)} ms; one that is nowhere: ${nowhere.toFixed(1)} ms`);
      if (Math.abs(closed - nowhere) > NOISE_MS) faults.push(`${address}: a word in ${many} closed titles takes ${(closed - nowhere).toFixed(1)} ms longer than one that is nowhere`);
    }
  }
  await browser.close();
  if (faults.length > 0) throw new Error(`Search gives a hint:\n  ${faults.join('\n  ')}`);
})().catch((error) => { console.error(error.message); process.exit(1); });
