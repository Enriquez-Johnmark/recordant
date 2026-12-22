// The security headers in a real browser (Q6, D-170): what the policy is
// there to stop does not happen. Needs only the web server.
//
//   node tests/browser/headers-flow.cjs
const http = require('node:http');
const { launch, browser } = require('./support/browser.cjs');

const app = process.env.APP_URL || 'http://localhost:8000';
const check = (fine, what) => { if (!fine) throw new Error(`failed: ${what}`); console.log(`ok: ${what}`); };

(async () => {
  // Another site: a script, an answer anyone may read, and a page with ours in a frame.
  const asked = [];
  const other = http.createServer((request, answer) => {
    asked.push(request.url);
    if (request.url === '/script.js') {
      answer.setHeader('content-type', 'text/javascript').end('window.ranElsewhere = true');
    } else if (request.url === '/frame') {
      answer.setHeader('content-type', 'text/html').end(`<iframe src="${app}/login"></iframe>`);
    } else {
      answer.setHeader('access-control-allow-origin', '*').end('hello');
    }
  });
  await new Promise((ready) => { other.listen(0, '127.0.0.1', ready); });
  const elsewhere = `http://127.0.0.1:${other.address().port}`;

  // Firefox also tells that our cookies stay out of another site's page.
  const b = await launch({ expected: /Content[- ]Security[- ]Policy|cross-site context/i });
  const p = await b.newPage();
  const blocked = [];
  p.on('console', (message) => { if (/Content Security Policy/i.test(message.text())) blocked.push(message.text()); });
  await p.goto(`${app}/login`);
  await p.getByLabel('Password', { exact: true }).waitFor();
  check(blocked.length === 0, 'our own page runs, and nothing of it is blocked');

  // As a hole in a page would add them: as text, not by a script of ours.
  await p.route(`${app}/login`, async (route) => {
    const answer = await route.fetch();
    const body = (await answer.text()).replace('</body>', `<script>window.ranInline = true</script><script src="${elsewhere}/script.js"></script><img src="x" onerror="window.ranHandler = true"></body>`);
    await route.fulfill({ response: answer, body });
  });
  await p.goto(`${app}/login`);
  await p.getByLabel('Password', { exact: true }).waitFor();
  const ran = await p.evaluate(() => [window.ranInline, window.ranElsewhere, window.ranHandler]);
  check(ran.every((it) => it === undefined), 'no script without the number runs, ours or from elsewhere');
  // WebKit asks for scripts while it is still reading the page, before it
  // looks at the policy, and then does not run them.
  if (browser !== 'webkit') check(!asked.includes('/script.js'), 'nor is it asked for');

  const sent = await p.evaluate((url) => fetch(url).then(() => 'sent', () => 'refused'), `${elsewhere}/take`);
  check(sent === 'refused' && !asked.includes('/take'), 'a page sends nothing to another site');

  // Asked of what the frame loads and not of the frame: Firefox never answers
  // for one it has blocked.
  await p.unrouteAll();
  const framed = [];
  p.on('request', (request) => { if (request.url().startsWith(app)) framed.push(new URL(request.url()).pathname); });
  await p.goto(`${elsewhere}/frame`, { waitUntil: 'networkidle' });
  check(framed.join() === '/login', 'another site cannot show ours in a frame');

  await b.close();
  other.close();
})().catch((e) => { console.error(e); process.exit(1); });
