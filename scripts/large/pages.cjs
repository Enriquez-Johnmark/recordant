// Opens every main page on the large database, as an admin and as someone in
// a team, and reads in PostgreSQL's own log what each query did (Q5, D-174).
// It fails when a query reads more than a tenth as many rows of a large table
// as there are Documents, or when a page takes longer than a second.
//
// Called by scripts/large-database.sh, which made the database and the log.
const { chromium } = require('playwright');
const { execFileSync } = require('child_process');
const crypto = require('crypto');
const fs = require('fs');
const path = require('path');

const out = process.argv[2];
const base = `http://127.0.0.1:${process.env.LARGE_WEB_PORT}`;
const ask = (query) => execFileSync(process.env.LARGE_PSQL, [process.env.LARGE_ADMIN, '-X', '-q', '-At', '-c', query]).toString().trim();

// PostgreSQL plans a statement for its values five times, and may then keep
// one plan for any values: each page is opened often enough to meet both.
const TIMES = 12;
const SLOWEST_MS = 1000;
// Looking for words anywhere in a title reads every title until there is a
// search index (W4.4), and is held to the time alone.
const READS_ALL = '/related?text=';

const id = (kind, n, company = 1) => `01KC${kind}${String(company * 1e9 + n).padStart(20, '0')}`;
const documents = Number(ask(`SELECT count(*) FROM documents WHERE company_id = '01KCCM${'1'.padStart(20, '0')}' AND status = 'filed'`));
// In a small table, reading all of it is the right plan.
const MOST_ROWS = Math.max(documents / 10, 5000);
const large = new Set(ask(`SELECT relname FROM pg_class WHERE relkind = 'r' AND relnamespace = 'public'::regnamespace AND reltuples > ${documents / 2}`).split('\n'));
const type = ask(`SELECT document_type_id FROM documents WHERE id = '${id('DC', 20)}'`);
const long = id('FD', 1);
const shared = ask(`SELECT a.folder_id FROM users u, LATERAL folder_access(u.id) a JOIN documents d ON d.folder_id = a.folder_id AND d.trashed_at IS NULL
                    WHERE u.email = 'person4@large.test' AND a.level_rank > 1 GROUP BY 1 ORDER BY count(*) DESC LIMIT 1`);
const sharedDocument = ask(`SELECT id FROM documents WHERE folder_id = '${shared}' AND trashed_at IS NULL ORDER BY id LIMIT 1`);

/** [address, what must be in the answer, so that an empty page is no pass]. */
const everyone = (folder, document) => [
  ['/inbox', 'waiting.pdf'],
  [`/folders?folder=${folder}`, '"title":'],
  [`/folders?folder=${folder}&page=3`, '"title":'],
  [`/folders?folder=${folder}&sort=amount&direction=desc`, '"title":'],
  [`/folders?folder=${folder}&sort=reference`, '"title":'],
  [`/folders?folder=${folder}&official=yes&dated_from=2021-01-01&expired=no`, '"title":'],
  [`/folders?folder=${folder}&reference=ref-1`, '"title":'],
  [`/documents/${document}`, '"versions":'],
  [`/documents/${document}/related?text=invoice`, 'invoice'],
  ['/contacts', 'Supply '],
  ['/contacts?q=santos&role=client', 'Santos Supply'],
  [`/contacts/${id('CN', 7)}`, 'Supply 7'],
  ['/projects', 'Works at Lot'],
  ['/projects?q=P-12&status=active', 'Works at Lot 12'],
  [`/projects/${id('PR', 7)}`, 'Works at Lot 7'],
  ['/account', 'Person'],
];
const readers = {
  'person1@large.test': [
    ...everyone(long, id('DC', 20)),
    [`/folders?folder=${long}&type=${type}`, '"title":'],
    [`/folders?folder=${long}&tab=access`, 'Person'],
    ['/trash', '"title":'],
    ['/activity', '"at":'],
    ['/activity?kind=access', '"at":'],
    ['/activity?person=5', '"at":'],
    ['/activity?kind=access&person=5&from=2020-01-01', '"at":'],
    ['/activity?kind=people', '"entries":'],
    [`/activity?about=${id('DC', 20)}`, '"at":'],
    [`/activity?from=2020-01-01&to=2020-02-01`, '"entries":[]'],
    ['/people', 'Person 5'],
    ['/roles', 'Team 5'],
    ['/document-types', 'Bank Statement'],
    ['/company-settings', 'Dela Cruz'],
  ],
  'person4@large.test': everyone(shared, sharedDocument).filter(([address]) => address !== '/inbox' && !address.includes('page=3')),
};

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
  await page.waitForURL('**/inbox');
  return page.context().request;
}

/** The plans PostgreSQL has written since the last call. */
let readTo = 0;
let asked = 0;
async function plans() {
  // A query of our own marks the end: once it is there, all before it is.
  const mark = `plans up to ${++asked}`;
  ask(`SELECT '${mark}'`);
  for (let wait = 0; wait < 100; wait++) {
    const file = fs.openSync(process.env.LARGE_LOG);
    const bytes = Buffer.alloc(fs.fstatSync(file).size - readTo);
    fs.readSync(file, bytes, 0, bytes.length, readTo);
    fs.closeSync(file);
    const text = bytes.toString();
    if (text.includes(mark) && text.endsWith('\n')) {
      readTo += bytes.length;
      return text.trim().split('\n').map((line) => JSON.parse(line).message ?? '')
        .filter((message) => /^duration: .* plan:\n/.test(message))
        .map((message) => ({ ms: Number(/^duration: ([\d.]+)/.exec(message)[1]), ...JSON.parse(message.slice(message.indexOf('\n'))) }))
        .filter((plan) => !plan['Query Text'].includes('plans up to '));
    }
    await new Promise((done) => setTimeout(done, 50));
  }
  throw new Error('the log does not show what was asked');
}

/** Every reading of a large table in a plan, with the rows it went through. */
function readings(node, found = []) {
  if (large.has(node['Relation Name']) && 'Actual Loops' in node) {
    // Counting in an index alone reads no row of the table, but for the pages
    // not vacuumed yet.
    const rows = node['Node Type'] === 'Index Only Scan' ? node['Heap Fetches']
      : (node['Actual Rows'] + (node['Rows Removed by Filter'] ?? 0) + (node['Rows Removed by Index Recheck'] ?? 0)) * node['Actual Loops'];
    found.push({ rows, table: node['Relation Name'], how: [node['Node Type'], node['Index Name']].filter(Boolean).join(' on ') });
  }
  for (const child of node.Plans ?? []) readings(child, found);
  return found;
}

(async () => {
  const browser = await chromium.launch();
  const faults = [];
  const report = ['| Who | Page | Slowest | Queries | Most rows read of a large table |', '|---|---|---|---|---|'];
  const kept = [];
  for (const [email, pages] of Object.entries(readers)) {
    const request = await signIn(browser, email);
    const who = email === 'person1@large.test' ? 'Admin' : 'Team';
    for (const [address, wanted] of pages) {
      await plans();
      const times = [];
      for (let time = 0; time < TIMES; time++) {
        const from = performance.now();
        const answer = await request.get(`${base}${address}`, { maxRedirects: 0 });
        const body = (await answer.text()).replaceAll('&quot;', '"');
        times.push(performance.now() - from);
        if (answer.status() !== 200 || !body.includes(wanted)) throw new Error(`${address} as ${email} answered ${answer.status()} without ${wanted}`);
      }
      const ran = await plans();
      if (ran.length === 0) throw new Error(`no plan was logged for ${address}`);
      const worst = ran.flatMap((plan) => readings(plan.Plan).map((reading) => ({ ...reading, plan }))).sort((a, b) => b.rows - a.rows)[0];
      // The first is left out: it also warms up what a running server has warm.
      const slowest = Math.max(...times.slice(1));
      const shown = address.replace(/01[0-9A-Z]{24}/g, '…');
      report.push(`| ${who} | \`${shown}\` | ${Math.round(slowest)} ms | ${Math.round(ran.length / TIMES)} | ${worst ? `${worst.rows.toLocaleString('en')} of \`${worst.table}\` (${worst.how})` : 'none'} |`);
      console.log(`${who} ${shown}: ${Math.round(slowest)} ms, ${worst ? `${worst.rows} rows of ${worst.table} by ${worst.how}` : 'no large table'}`);
      if (worst) kept.push({ who, address, ...worst });
      if (slowest > SLOWEST_MS) faults.push(`${who} ${address} took ${Math.round(slowest)} ms`);
      if (worst && worst.rows > MOST_ROWS && !address.includes(READS_ALL)) faults.push(`${who} ${address} read ${worst.rows} rows of ${worst.table} (${worst.how})`);
    }
  }
  await browser.close();
  fs.writeFileSync(path.join(out, 'pages.md'), `${report.join('\n')}\n`);
  fs.writeFileSync(path.join(out, 'plans.json'), JSON.stringify(kept, null, 1));
  if (faults.length > 0) throw new Error(`with ${documents} Documents:\n  ${faults.join('\n  ')}`);
})().catch((error) => { console.error(error.message); process.exit(1); });
