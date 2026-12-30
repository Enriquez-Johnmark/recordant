// The browser every flow opens (Q7, D-172), and what is asked of every page
// in it: no error in its console. What a page shows is `pictured`'s to ask.
//
// BROWSER is chromium (the default), firefox or webkit.
const playwright = require('playwright');

const name = process.env.BROWSER || 'chromium';

/** What each page has asked for and has no answer to yet. */
const unanswered = new WeakMap();

/** `expected` is what the console says of a fault the flow makes itself. */
async function launch({ expected } = {}) {
  if (!['chromium', 'firefox', 'webkit'].includes(name)) throw new Error(`BROWSER is ${name}, not chromium, firefox or webkit`);
  const browser = await playwright[name].launch();
  console.log(`in ${name} ${browser.version()}`);
  const errors = [];

  // A page that goes away and was not closed by its flow is the browser's own
  // fault: WebKit on GitHub's machines does it now and then, in any flow.
  // scripts/browser-flows.sh looks for this line and starts the flow again,
  // once.
  let closing = false;
  const gone = (page, how) => {
    if (!closing) console.log(`browser fault: ${name} ${how} ${page.url()} by itself`);
  };

  // Firefox on GitHub's machines now and then drops all that its very first
  // page asked for, a millisecond after asking, and waits for it for good.
  // That page alone, and only when it dropped what is there to be had.
  let opened = false;
  const firstPage = (page) => {
    const goto = page.goto.bind(page);
    page.goto = async (url, options) => {
      if (opened || name !== 'firefox') return goto(url, options);
      opened = true;
      const dropped = [];
      const others = new Set();
      const drop = (request) => {
        const why = request.failure()?.errorText;
        if (why === 'NS_BINDING_ABORTED') dropped.push(request.url());
        else others.add(why);
      };
      page.on('requestfailed', drop);
      try {
        return await goto(url, options);
      } catch (error) {
        // Of some it never says that it dropped them.
        const silent = [...(unanswered.get(page) ?? [])].map((request) => request.url());
        const ours = [...dropped, ...silent].filter((one) => one.includes('/build/assets/'));
        if (error.name === 'TimeoutError' && ours.length > 0 && (await fetch(ours[0])).ok) console.log(`browser fault: firefox dropped ${ours.length} files of ${url} by itself`);
        else console.log(`firefox opened no first page: ${dropped.length} dropped, ${silent.length} without an answer, others failed with: ${[...others].join(', ') || 'nothing'}`);
        throw error;
      } finally {
        page.off('requestfailed', drop);
      }
    };
  };

  const watch = (page) => {
    firstPage(page);
    page.on('crash', () => gone(page, 'crashed on'));
    page.on('close', () => gone(page, 'closed'));
    const closePage = page.close.bind(page);
    page.close = async (options) => {
      page.removeAllListeners('close');
      await closePage(options);
    };
    const asked = new Set();
    unanswered.set(page, asked);
    page.on('request', (request) => asked.add(request));
    page.on('requestfinished', (request) => asked.delete(request));
    page.on('requestfailed', (request) => asked.delete(request));
    page.on('pageerror', (error) => errors.push(`${page.url()}: ${error.message}`));
    // An answer such as 422 is part of what a check asks for, and the
    // browser reports each; what the page itself reports is a fault.
    page.on('console', (message) => {
      if (message.type() === 'error' && !/status of 4\d\d/.test(message.text()) && !expected?.test(message.text())) errors.push(`${page.url()}: ${message.text()}`);
    });
  };

  // WebKit is asked for less movement, as someone may ask their device: on
  // GitHub's machines it now and then crashes while a dialog or a menu moves
  // in. In the other two they move.
  const still = name === 'webkit' ? { reducedMotion: 'reduce' } : {};
  const newContext = browser.newContext.bind(browser);
  browser.newContext = async (options) => {
    const context = await newContext({ ...still, ...options });
    context.on('page', watch);
    const closeContext = context.close.bind(context);
    context.close = async (options) => {
      for (const page of context.pages()) page.removeAllListeners('close');
      await closeContext(options);
    };
    return context;
  };
  browser.newPage = async (options) => (await browser.newContext(options)).newPage();

  const close = browser.close.bind(browser);
  browser.close = async () => {
    closing = true;
    await close();
    if (errors.length > 0) throw new Error(`failed: errors in the browser's console\n${errors.join('\n')}`);
    // scripts/browser-flows.sh looks for this line: a flow that ends without
    // it was never asked.
    console.log("ok: no error in the browser's console");
  };
  return browser;
}

/** At the first sign-in, set up an authenticator app and not a passkey. */
async function withTheApp(page) {
  // Without passkeys the page offers the app at once. WebKit on Linux has
  // one half of them; this asks what the page does (lib/webauthn.ts).
  if (await page.evaluate(() => 'PublicKeyCredential' in window && !!navigator.credentials)) {
    await page.getByRole('button', { name: 'Use an authenticator app instead' }).click();
  }
}

/**
 * Type a day (`2026-01-05`) into the date field that has the focus, month
 * first as an American keyboard has it.
 */
async function typeDay(page, day) {
  const [year, month, date] = day.split('-');
  await page.keyboard.type(`${month}${date}${year}`);
  const field = page.locator('*:focus');
  const kept = await field.inputValue();
  if (kept === day) return;
  // WebKit on Linux takes no typed parts of a day, unlike Safari.
  if (name !== 'webkit') throw new Error(`failed: ${day} was typed and the field has “${kept}”`);
  console.log(`webkit kept “${kept}” of the day typed; filled in instead`);
  await field.fill(day);
}

/**
 * Wait until every request of the page has its answer, and a fifth of a
 * second more for what it draws. Playwright's `networkidle` is said once for
 * each page loaded: after a save in place it waits for nothing.
 */
async function settle(page) {
  const asked = unanswered.get(page);
  const latest = performance.now() + 30000;
  let since = performance.now();
  while (performance.now() - since < 200) {
    if (performance.now() > latest) throw new Error(`failed: no answer to ${[...asked].map((request) => request.url()).join(', ')}`);
    await page.waitForTimeout(20);
    if (asked.size > 0) since = performance.now();
  }
}

module.exports = { launch, withTheApp, typeDay, settle, browser: name };
