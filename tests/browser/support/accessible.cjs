// What the browser checks of a screen ask of everyone being able to use it
// (W2.13, D-158): axe-core's rules, and a run with the keyboard alone.
const path = require('path');
const axe = require('axe-core');

/**
 * Fails on any serious or critical issue axe finds on the page as it is now,
 * or in the one element `within` selects: an open menu holds the focus and
 * hides the page behind it, which axe would take for hidden things in reach.
 * With `ifOpen`, the whole page when that element is not there.
 */
async function accessible(p, what, within = null, ifOpen = false) {
  await p.evaluate(axe.source);
  const look = async () => {
    // Text still fading in has no colour of its own yet.
    await p.evaluate(() => Promise.all(document.getAnimations().map((animation) => animation.finished.catch(() => null))));
    const { violations } = await p.evaluate(([part, maybe]) => window.axe.run(part && !(maybe && !document.querySelector(part)) ? part : document, { resultTypes: ['violations'] }), [within, ifOpen]);
    return violations.filter(({ impact }) => impact === 'serious' || impact === 'critical');
  };
  let found = await look();
  if (found.length > 0) {
    // A message may have come up just then. What is wrong with the page is
    // still wrong a moment later.
    await p.waitForTimeout(500);
    found = await look();
  }
  if (found.length > 0) {
    const told = found.map(({ id, help, nodes }) => `${id}: ${help}\n${nodes.map((node) => `    ${node.html.slice(0, 200)}\n      ${node.failureSummary.split('\n').slice(1).join(' ')}`).join('\n')}`);
    throw new Error(`failed: ${what} has accessibility issues\n${told.join('\n')}`);
  }
  console.log(`ok: ${what} has no serious accessibility issue`);
}

/** Fails when the page scrolls sideways, and names what is too wide for it. */
async function noScroll(p, what) {
  const wide = await p.evaluate(() => (document.documentElement.scrollWidth <= innerWidth ? null : [...document.querySelectorAll('body *')]
    .filter((element) => element.getBoundingClientRect().right > innerWidth).map((element) => element.outerHTML.slice(0, 200))));
  if (wide) throw new Error(`failed: ${what} scrolls sideways\n${wide.slice(-5).join('\n')}`);
  console.log(`ok: ${what} does not scroll sideways`);
}

/** Whether where the focus is can be seen: an outline or a ring. */
const shown = () => {
  const { outlineStyle, outlineWidth, boxShadow } = getComputedStyle(document.activeElement);
  // Tailwind's empty rings are shadows of no size.
  const ring = boxShadow !== 'none' && boxShadow.split(/,(?![^(]*\))/).some((shadow) => /[1-9]/.test(shadow.replace(/(rgba?|oklch|oklab|lab|color)\([^)]*\)/g, '')));
  return (outlineStyle !== 'none' && parseFloat(outlineWidth) > 0) || ring;
};

/**
 * Press Tab until `target` has the focus, as someone without a mouse does,
 * and check that every stop on the way can be seen. With `back`, Shift and
 * Tab: for what comes before the focus, since Firefox goes on from the end of
 * a page to its own buttons and not to the top of the page.
 */
async function reach(p, target, what, { back = false } = {}) {
  const key = back ? 'Shift+Tab' : 'Tab';
  await target.waitFor();
  const wanted = await target.elementHandle();
  const here = () => wanted.evaluate((element) => element === document.activeElement);
  for (let stops = 0; stops < 200; stops += 1) {
    if (await here()) {
      console.log(`ok: ${key} reaches ${what}`);
      return;
    }
    await p.keyboard.press(key);
    // A ring may fade in.
    const onPage = await p.evaluate(() => document.activeElement !== document.body);
    if (onPage && !(await p.waitForFunction(shown, null, { timeout: 1000 }).then(() => true, () => false))) {
      throw new Error(`failed: the focus cannot be seen on ${await p.evaluate(() => document.activeElement.outerHTML.slice(0, 200))}`);
    }
  }
  throw new Error(`failed: ${key} does not reach ${what}`);
}

/** What is open over the page and keeps the focus: a dialog, a menu or a list to choose from. */
const OVER = '[role=dialog], [role=alertdialog], [role=menu], [role=listbox]';

/** A screenshot of the page or of one part of it, and `accessible` for the page. */
async function pictured(p, file, options = {}) {
  await p.screenshot({ path: file, fullPage: true, ...options });
  await accessible('page' in p ? p.page() : p, path.basename(file, '.png'), OVER, true);
}

module.exports = { accessible, pictured, reach, noScroll };
