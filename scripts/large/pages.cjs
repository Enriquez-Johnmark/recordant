// Opens every main page on the large database, as an admin and as someone in
// a team, and reads in PostgreSQL's own log what each query did (Q5, D-174).
// It fails when a query reads more than a tenth as many rows of a large table
// as there are Documents, or when a page takes longer than a second.
// One that took longer once, and most times did not, is opened twice as often
// again, and then has to be quick every time.
//
// Called by scripts/large-database.sh, which made the database and the log.
const { chromium } = require('playwright');
const { execFileSync } = require('child_process');
const fs = require('fs');
const path = require('path');
const { ask, base, id, signIn } = require('./support.cjs');

const out = process.argv[2];

// PostgreSQL plans a statement for its values five times, and may then keep
// one plan for any values: each page is opened often enough to meet both.
const TIMES = 12;
const SLOWEST_MS = 1000;
// Looking for words anywhere in a title reads every title, and a search for
// a common word, or for none, goes through every Document once: these are
// held to the time alone. One for a rare word reads only what has it (W4.4,
// D-204).
const EVERYWHERE = { text: 'lease renewed year' };
// Three words that are on every page of every file are the worst a search can
// be asked: PostgreSQL goes through all the pages for each. D-064 moves Search
// to an engine of its own once one search in twenty takes over 1.5 seconds;
// here it may take twice that, on a machine that also writes every plan down.
const SLOWEST_SEARCH_MS = 3000;
// The most that can be asked of Facts: 20,000 true on one day, each compared
// with what the question means (W14.18, D-246).
const EVERY_FACT = { text: 'kanino ang lot', true_on: '2026-01-15' };
const HARDEST = [EVERYWHERE.text, EVERY_FACT.text];
// Counting Documents by type, all that ever expired, and what every checklist misses are the same (W10.7).
// So is counting what no longer has to be kept (W11.1), and what is on a legal hold for the reader, here with nearly the whole company on one (W11.2).
// And which disposals the reader may know of: each Document that went in one is asked (W11.3).
const readsAll = (address, form) => ['/reports', '/legal-holds', '/disposals'].includes(address) || address.startsWith('/retention') || address.includes('when=passed') || address.includes('report=missing') || address.includes('/related?text=') || (form && !form.text?.startsWith('scan-'));

const documents = Number(ask(`SELECT count(*) FROM documents WHERE company_id = '01KCCM${'1'.padStart(20, '0')}' AND status = 'filed'`));
// In a small table, reading all of it is the right plan.
const MOST_ROWS = Math.max(documents / 10, 5000);
const large = new Set(ask(`SELECT relname FROM pg_class WHERE relkind = 'r' AND relnamespace = 'public'::regnamespace AND reltuples > ${documents / 2}`).split('\n'));
const type = ask(`SELECT document_type_id FROM documents WHERE id = '${id('DC', 20)}'`);
const long = id('FD', 1);
const ranged = ask(`SELECT d.document_type_id || '&field=' || k FROM documents d, jsonb_object_keys(d.type_details) k WHERE d.folder_id = '${long}' ORDER BY d.id LIMIT 1`);
/** Who can open what is asked of one company (D-250). */
const asCompany = (query) => ask(`SET app.company_id = '${id('CM', 1, 0)}'; ${query}`);
const shared = asCompany(`SELECT a.folder_id FROM users u, LATERAL folder_access(u.id) a JOIN documents d ON d.folder_id = a.folder_id AND d.trashed_at IS NULL
                    WHERE u.email = 'person4@large.test' AND a.level_rank > 1 GROUP BY 1 ORDER BY count(*) DESC LIMIT 1`);
const sharedDocument = ask(`SELECT id FROM documents WHERE folder_id = '${shared}' AND trashed_at IS NULL ORDER BY id LIMIT 1`);

/** One that both of them can open: an admin opens nearly every Folder. */
const template = asCompany(`SELECT d.id FROM users u, LATERAL folder_access(u.id) a JOIN documents d ON d.folder_id = a.folder_id AND d.trashed_at IS NULL
  JOIN versions v ON v.document_id = d.id JOIN version_states s ON s.version_id = v.id AND s.state = 'official'
  JOIN original_files o ON o.version_id = v.id AND o.media_type LIKE '%wordprocessingml%' WHERE u.email = 'person4@large.test' ORDER BY d.id LIMIT 1`);

/** [address, what must be in the answer, so that an empty page is no pass, and the form to send it, if any]. */
const everyone = (folder, document, rare) => [
  ['/inbox', 'waiting.pdf'],
  [`/folders?folder=${folder}`, '"title":'],
  [`/folders?folder=${folder}&page=3`, '"title":'],
  [`/folders?folder=${folder}&sort=amount&direction=desc`, '"title":'],
  [`/folders?folder=${folder}&sort=reference`, '"title":'],
  [`/folders?folder=${folder}&official=yes&dated_from=2021-01-01&expired=no`, '"title":'],
  [`/folders?folder=${folder}&reference=ref-1`, '"title":'],
  [`/documents/${document}`, '"versions":'],
  ['/projects/find?q=lot%2012', 'Works at Lot 12'],
  [`/documents/${document}/related?text=invoice`, 'invoice'],
  ['/contacts', 'Supply '],
  ['/contacts?q=santos&role=client', 'Santos Supply'],
  [`/contacts/${id('CN', 7)}`, 'Supply 7'],
  [`/contacts/${id('CN', 5)}`, '"link_types":"'],
  [`/contacts/${id('CN', 5)}?type=${type}&documents=2`, '"link_types":"'],
  // A name only its duplicate has finds the one that was kept (W14.13).
  ['/contacts?q=bautista%20supply%2033', 'Santos Supply 5'],
  ['/projects?q=lot%2033&status=all', 'Works at Lot 5'],
  ['/projects', 'Works at Lot'],
  ['/projects?q=P-12&status=active', 'Works at Lot 12'],
  [`/projects/${id('PR', 7)}`, 'Works at Lot 7'],
  // 1,000 Facts of one Contact and of one Project (W14.12).
  [`/contacts/${id('CN', 5)}/facts`, 'Rent of unit'],
  [`/contacts/${id('CN', 5)}/facts?on=2012-03-04`, 'Rent of unit'],
  [`/projects/${id('PR', 5)}/facts?on=2012-03-04`, 'Rent of unit'],
  [`/projects/${id('PR', 5)}`, '"link_types":"'],
  // A hundred templates among them (W14.10).
  ['/templates', '"asks_contact":true'],
  [`/templates/${template}`, '"asks_project":true'],
  // A few of the thousands each was told of; every page counts them (W10.5).
  ['/notifications', '"kind":"filed"'],
  // With the Drafts that wait for one's approval (W10.1).
  ['/requests', '"state":"filled"'],
  ['/requests', '"to_approve":[{'],
  // The reports (W10.7); the first counts every Document once.
  ['/reports', '"no_official":'],
  ['/reports?report=expiring&when=90', '"expiry_date":'],
  ['/reports?report=expiring&when=passed&page=3', '"expiry_date":'],
  ['/reports?report=inbox', '"filename":'],
  ['/reports?report=missing&page=2', '"checklist":'],
  ['/account', 'Person'],
  ['/search', '"answer":null'],
  // One file says it, by its number with and without dashes; one title in
  // six has the word; and every file says these.
  ['/search', '"documents":[{', { text: `scan-${rare}` }],
  ['/search', '"documents":[{', { text: 'permit', sort: 'oldest', dated_from: '2021-01-01' }],
  ['/search', '"documents":[{', EVERYWHERE],
  ['/search', '"documents":[{', { ...EVERYWHERE, page: '40', status: 'official' }],
  ['/search', '"documents":[{', { type, sort: 'title' }],
  ['/search', '"name":"Rent of lot ', EVERY_FACT],
  // While someone types (W14.8): one title in six has it.
  ['/search/suggestions', '"title":', { text: 'permit' }],
];
const link = ask(`SELECT lpad(count(*)::text, 40, '0') FROM share_links WHERE company_id = '${id('CM', 1, 0)}'`);
const readers = {
  'person1@large.test': [
    ...everyone(long, id('DC', 20), 20),
    [`/folders?folder=${long}&type=${type}`, '"title":'],
    [`/folders?folder=${long}&type=${ranged}&value_from=2025-02-01&value_to=2026-10-31`, '"title":'],
    [`/folders?folder=${long}&tab=access`, 'Person'],
    ['/trash', '"title":'],
    // Words of nearly every file, looked for in Trash alone (W9.3).
    ['/trash', '"title":', { text: 'lease renewed' }],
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
    ['/link-types', 'Contract of'],
    ['/checklists', 'List 80'],
    ['/usage', '"stored_bytes":'],
    // One of them, and the list (W15.4).
    ['/imports', '"to_send":'],
    [`/imports/${id('MP', 1)}`, '"filed":'],
    ['/company-settings', 'Dela Cruz'],
    ['/support-access', '"ticket":'],
    // Thousands of Documents on one, and what one was about long ago (W11.2).
    ['/legal-holds', '"documents":'],
    // What is past its retention, a page far down it, and what lacks the day (W11.1).
    ['/retention', '"until":"20'],
    ['/retention?page=20', '"until":"20'],
    ['/retention?which=no_day', '"until":null'],
    // Industry packs of 40 types each, and one that was never switched on (W13.1).
    ['/packs', '"news":true'],
    [`/packs/${id('PK', 12, 0)}`, '"standing":"new"'],
    // 500 connections (W15.1).
    ['/connections', '"key_end":"0500"'],
    // What someone outside opens, among 20,000 links (W12.1).
    [`/shared/${link}`, '"state":"open"'],
    // 200 people outside, and the Access tab of a Folder opened to all (W12.2).
    ['/people/outside', '"name":"Outside 200"'],
    ['/upload-links', '"for_whom":"Client 1"'],
    // The address for scans, 100 senders and 5,000 emails (W10.4).
    ['/scan-to-email', '"state":"held"'],
    [`/send/${'1'.padStart(40, '0')}`, '"state":"open"'],
    // 200 disposals of 100 each, the one that waits and one that is done (W11.3).
    ['/disposals', '"documents":100'],
    [`/disposals/${id('DP', 201, 0)}`, '"title":'],
    [`/disposals/${id('DP', 7, 0)}`, '"sha256":'],
    // What the company holds about one person (W11.4): a rare name, and
    // words that stand in more Documents and entries than a report has.
    ['/personal-data', '"found":{"documents":[{', { names: 'scan-20\nSantos Supply 6' }],
    ['/personal-data', '"more_documents":true', { names: EVERYWHERE.text }],
  ],
  'person4@large.test': everyone(shared, sharedDocument, Number(sharedDocument.slice(-9))).filter(([address]) => !['/inbox', '/reports?report=inbox'].includes(address) && !address.includes('page=3')),
};

/** Someone outside, in the portal (W12.2). */
const portal = `/portal/${id('CM', 1, 0)}`;
readers['outside1@client.test'] = [
  [portal, '"filename":'],
  [`${portal}/folders/${long}`, '"title":'],
  [`${portal}/folders/${long}?page=3`, '"title":'],
  [`${portal}/documents/${id('DC', 20)}`, '"title":'],
];

/** What other software asks, with the key of someone's connection (W15.1). */
readers['The API'] = [
  [`/api/v1/folders?per_page=100`, '"name":'],
  [`/api/v1/folders/${long}/documents?per_page=100`, '"title":'],
  [`/api/v1/folders/${long}/documents?page=3&sort=reference`, '"title":'],
  [`/api/v1/documents/${id('DC', 20)}`, '"versions":'],
  ['/api/v1/contacts?per_page=100', '"name":'],
  [`/api/v1/contacts/${id('CN', 1)}`, '"name":'],
  [`/api/v1/contacts/${id('CN', 1)}/documents`, '"title":'],
  ['/api/v1/projects?per_page=100', '"name":'],
  [`/api/v1/projects/${id('PR', 1)}/documents`, '"title":'],
];
const key = `rcd_${'500'.padStart(40, '0')}`;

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
    const api = email === 'The API';
    const context = api ? await browser.newContext({ extraHTTPHeaders: { authorization: `Bearer ${key}` } }) : await signIn(browser, email);
    const { request } = context;
    const token = async () => decodeURIComponent((await context.cookies()).find((cookie) => cookie.name === 'XSRF-TOKEN').value);
    const who = api ? 'API' : { 'person1@large.test': 'Admin', 'outside1@client.test': 'Outside' }[email] ?? 'Team';
    for (const [address, wanted, form] of pages) {
      await plans();
      /** How long each of `many` openings took, one after the other. */
      const opened = async (many) => {
        const times = [];
        for (let time = 0; time < many; time++) {
          const headers = form && { 'x-xsrf-token': await token() };
          let from, answer;
          for (;;) {
            from = performance.now();
            answer = form ? await request.post(`${base}${address}`, { form, headers, maxRedirects: 0 }) : await request.get(`${base}${address}`, { maxRedirects: 0 });
            if (answer.status() !== 429) break;
            // Quicker than one person may ask: go on when they may again.
            await new Promise((done) => setTimeout(done, 1000 * Number(answer.headers()['retry-after'] ?? 60)));
          }
          const body = (await answer.text()).replaceAll('&quot;', '"');
          times.push(performance.now() - from);
          if (answer.status() !== 200 || !body.includes(wanted)) throw new Error(`${address} ${form ? JSON.stringify(form) : ''} as ${email} answered ${answer.status()} without ${wanted}`);
        }
        return times;
      };
      const times = await opened(TIMES);
      const ran = await plans();
      if (ran.length === 0) throw new Error(`no plan was logged for ${address}`);
      const worst = ran.flatMap((plan) => readings(plan.Plan).map((reading) => ({ ...reading, plan }))).sort((a, b) => b.rows - a.rows)[0];
      // The first is left out: it also warms up what a running server has warm.
      let slowest = Math.max(...times.slice(1));
      const usual = times.slice(1).sort((a, b) => a - b)[Math.floor((TIMES - 1) / 2)];
      // One opening held up by something else, or a page that is slow?
      if (slowest > 2 * usual && slowest - usual > 200) console.log(`  ${new Date().toISOString()} one opening of the next took ${Math.round(slowest)} ms, most ${Math.round(usual)} ms`);
      // GitHub's machine stands still now and then, and a statement that does
      // nothing then takes 350 ms. So a page that is quick but for that is
      // opened twice as often again, and must be in time every time.
      const most = [form?.text, form?.names].some((text) => HARDEST.includes(text)) ? SLOWEST_SEARCH_MS : SLOWEST_MS;
      if (slowest > most && usual <= most) {
        const again = Math.max(...await opened(2 * TIMES));
        console.log(`  the next was opened ${2 * TIMES} times more, since one opening took ${Math.round(slowest)} ms; the slowest of those took ${Math.round(again)} ms`);
        slowest = again;
      }
      const shown = `${address}${form ? ` ${JSON.stringify(form)}` : ''}`.replace(/01[0-9A-Z]{24}/g, '…');
      report.push(`| ${who} | \`${shown}\` | ${Math.round(slowest)} ms | ${Math.round(ran.length / TIMES)} | ${worst ? `${worst.rows.toLocaleString('en')} of \`${worst.table}\` (${worst.how})` : 'none'} |`);
      console.log(`${who} ${shown}: ${Math.round(slowest)} ms, ${worst ? `${worst.rows} rows of ${worst.table} by ${worst.how}` : 'no large table'}`);
      if (worst) kept.push({ who, address, ...worst });
      if (slowest > most) faults.push(`${who} ${shown} took ${Math.round(slowest)} ms (most openings ${Math.round(usual)} ms)`);
      if (worst && worst.rows > MOST_ROWS && !readsAll(address, form)) faults.push(`${who} ${shown} read ${worst.rows} rows of ${worst.table} (${worst.how})`);
    }
  }
  await browser.close();
  fs.writeFileSync(path.join(out, 'pages.md'), `${report.join('\n')}\n`);
  fs.writeFileSync(path.join(out, 'plans.json'), JSON.stringify(kept, null, 1));
  if (faults.length > 0) throw new Error(`with ${documents} Documents:\n  ${faults.join('\n  ')}`);
})().catch((error) => { console.error(error.message); process.exit(1); });
