// The browser every flow opens (Q7, D-172), and what is asked of every page
// in it: no error in its console. What a page shows is `pictured`'s to ask.
//
// BROWSER is chromium (the default), firefox or webkit.
const playwright = require('playwright');

const name = process.env.BROWSER || 'chromium';

/** `expected` is what the console says of a fault the flow makes itself. */
async function launch({ expected } = {}) {
  if (!['chromium', 'firefox', 'webkit'].includes(name)) throw new Error(`BROWSER is ${name}, not chromium, firefox or webkit`);
  const browser = await playwright[name].launch();
  console.log(`in ${name} ${browser.version()}`);
  const errors = [];

  const watch = (page) => {
    page.on('pageerror', (error) => errors.push(`${page.url()}: ${error.message}`));
    // An answer such as 422 is part of what a check asks for, and the
    // browser reports each; what the page itself reports is a fault.
    page.on('console', (message) => {
      if (message.type() === 'error' && !/status of 4\d\d/.test(message.text()) && !expected?.test(message.text())) errors.push(`${page.url()}: ${message.text()}`);
    });
  };

  const newContext = browser.newContext.bind(browser);
  browser.newContext = async (options) => {
    const context = await newContext(options);
    context.on('page', watch);
    return context;
  };
  browser.newPage = async (options) => (await browser.newContext(options)).newPage();

  const close = browser.close.bind(browser);
  browser.close = async () => {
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

module.exports = { launch, withTheApp, typeDay, browser: name };
