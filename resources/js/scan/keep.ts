// The Scan page keeps itself on the phone (W15.5, D-252): its own address and
// the scripts, styles and fonts it was made of, and nothing else.
// `public/scan-worker.js` gives them back when there is no connection.
const KEPT = 'recordant-scan-page';

/** Whether this page now opens without a connection. */
export async function keepThisPage(): Promise<boolean> {
    if (!('serviceWorker' in navigator) || !('caches' in window)) return false;
    await navigator.serviceWorker.register('/scan-worker.js');
    const cache = await caches.open(KEPT);
    if (!navigator.onLine) return (await cache.match('/scan', { ignoreVary: true })) !== undefined;

    const parts = [...new Set(performance.getEntriesByType('resource').map(({ name }) => name.replace(/#.*$/, '')))].filter((name) => name.startsWith(`${location.origin}/build/assets/`));
    const page = await fetch('/scan', { cache: 'no-store' });
    const written = await page.clone().text();
    // A new version may have come since this page was opened: keep that one
    // the next time, whole.
    const mine = document.querySelector<HTMLScriptElement>('script[type=module][src*="/build/assets/"]')?.src;
    if (!page.ok || !mine || !written.includes(new URL(mine).pathname)) return (await cache.match('/scan')) !== undefined;
    await cache.addAll(parts);
    await cache.put('/scan', page);
    const wanted = new Set([...parts, `${location.origin}/scan`]);
    for (const { url } of await cache.keys()) if (!wanted.has(url)) await cache.delete(url);
    return true;
}
