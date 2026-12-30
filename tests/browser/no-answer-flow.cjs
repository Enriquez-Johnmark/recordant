// What is said when Recordant gives no answer of its own: without a
// connection, and when something in front of it answers instead. Needs only
// the web server.
//
//   node tests/browser/no-answer-flow.cjs [folder for pictures]
const { launch } = require('./support/browser.cjs');
const { pictured } = require('./support/accessible.cjs');

const app = process.env.APP_URL || 'http://localhost:8000';
const dir = process.argv[2] || '.';
const check = (fine, what) => { if (!fine) throw new Error(`failed: ${what}`); console.log(`ok: ${what}`); };

(async () => {
  // The faults the flow makes itself, in the words of each browser.
  const b = await launch({ expected: /status of 502|ERR_FAILED|ERR_INTERNET_DISCONNECTED|due to access control checks|Load failed|Blocked by Web Inspector|Cross-Origin Request Blocked/i });
  for (const [size, viewport] of [['desktop', { width: 1280, height: 800 }], ['phone', { width: 390, height: 844 }]]) {
    const context = await b.newContext({ viewport });
    const p = await context.newPage();
    const picture = (name) => pictured(p, `${dir}/${name}.png`);
    await p.goto(`${app}/login`);
    const email = p.getByLabel('Email', { exact: true });
    // The page forgets the password after each try.
    const signIn = async () => {
      await p.getByLabel('Password', { exact: true }).fill('not a real password');
      await p.getByRole('button', { name: 'Continue', exact: true }).click();
    };
    await email.fill('maria@example.test');

    let answer = (route) => route.abort('failed');
    await p.route('**/login', (route) => (route.request().method() === 'POST' ? answer(route) : route.continue()));
    await signIn();
    await p.getByText('Recordant can’t be reached.').waitFor();
    await picture(`no-answer-connection-${size}`);
    check(await email.inputValue() === 'maria@example.test', `${size}: without a connection it says so, and the form stays`);

    answer = (route) => route.fulfill({ status: 502, contentType: 'text/html', body: '<h1>502 Bad Gateway</h1>' });
    await signIn();
    await p.getByText('That didn’t work. Try again in a moment.').waitFor();
    check(await p.locator('dialog, iframe').count() === 0, `${size}: an answer that is not ours is never shown`);
    check(await p.getByText('Recordant can’t be reached.').count() === 0, `${size}: the newest message takes the place of the one before`);
    await picture(`no-answer-gateway-${size}`);

    // Ours, with its own words beside the field.
    await p.unroute('**/login');
    await signIn();
    await p.getByText('These credentials do not match our records.').waitFor();
    console.log(`ok: ${size}: with the connection back it answers as before`);
    await context.close();
  }
  await b.close();
})().catch((e) => { console.error(e); process.exit(1); });
