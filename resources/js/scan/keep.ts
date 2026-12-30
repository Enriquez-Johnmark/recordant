// The Scan page keeps itself on the phone (W15.5, D-252): its own address and
// the scripts, styles and fonts it was made of, and nothing else.
// `public/scan-worker.js` gives them back when there is no connection.
const KEPT = 'recordant-scan-page';

const ASSETS = `${location.origin}/build/assets/`;

/**
 * What this page is made of: what it names, what it asked for since, and the
 * letters its styles name. Safari does not say what it had in its memory
 * already, which after signing in is the letters.
 */
async function partsOfThisPage(): Promise<string[]> {
    const named = [...document.querySelectorAll<HTMLScriptElement | HTMLLinkElement>('script[src], link[rel=stylesheet], link[rel=modulepreload]')].map((one) => ('src' in one ? one.src : one.href));
    const asked = performance.getEntriesByType('resource').map(({ name }) => name.replace(/#.*$/, ''));
    const parts = new Set([...named, ...asked].filter((name) => name.startsWith(ASSETS)));
    for (const style of [...parts].filter((name) => name.endsWith('.css'))) {
        const says = await (await fetch(style)).text();
        for (const [, letters = ''] of says.matchAll(/url\(["']?([^"')]+\.woff2)["']?\)/g)) parts.add(new URL(letters, style).href);
    }
    return [...parts];
}

/** Whether this page now opens without a connection. */
export async function keepThisPage(): Promise<boolean> {
    if (!('serviceWorker' in navigator) || !('caches' in window)) return false;
    await navigator.serviceWorker.register('/scan-worker.js');
    const cache = await caches.open(KEPT);
    if (!navigator.onLine) return (await cache.match('/scan', { ignoreVary: true })) !== undefined;

    const parts = await partsOfThisPage();
    const page = await fetch('/scan', { cache: 'no-store' });
    const written = await page.clone().text();
    // A new version may have come since this page was opened: keep that one
    // the next time, whole.
    const mine = [...document.querySelectorAll<HTMLScriptElement>('script[type=module][src*="/build/assets/"]')].map(({ src }) => new URL(src).pathname);
    if (!page.ok || mine.length === 0 || !mine.every((script) => written.includes(script))) return (await cache.match('/scan')) !== undefined;
    await cache.addAll(parts);
    await cache.put('/scan', page);
    const wanted = new Set([...parts, `${location.origin}/scan`]);
    for (const { url } of await cache.keys()) if (!wanted.has(url)) await cache.delete(url);
    return true;
}
