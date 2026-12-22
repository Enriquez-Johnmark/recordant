// Loaded before a browser flow (`node --require`), so that its browser goes
// through ZAP and nothing in the flow has to know (Q6, D-178).
const playwright = require('playwright');

const server = process.env.ZAP_PROXY;
if (!server) throw new Error('ZAP_PROXY is not set');
for (const name of ['chromium', 'firefox', 'webkit']) {
  const launch = playwright[name].launch.bind(playwright[name]);
  playwright[name].launch = (options = {}) =>
    launch({
      ...options,
      // Chromium goes around a proxy for this machine's own addresses
      // unless told not to.
      proxy: { server, bypass: '<-loopback>' },
    });
}
