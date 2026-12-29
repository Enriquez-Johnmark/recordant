// What lets the Scan page open without a connection (W15.5, D-252). The page
// itself keeps what it is made of (resources/js/scan/keep.ts); this only gives
// it back. It keeps nothing, and no other page, file or answer of Recordant
// is ever in there. Only the Scan page starts it.
const KEPT = 'recordant-scan-page';
const PATIENCE = 4000;

self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (event) => event.waitUntil(self.clients.claim()));

self.addEventListener('fetch', (event) => {
    const { request } = event;
    const { origin, pathname } = new URL(request.url);
    if (request.method !== 'GET' || origin !== self.location.origin) return;
    if (request.mode === 'navigate') {
        if (pathname === '/scan') event.respondWith(page(request));
        // Any other page needs the connection: this is what works without.
        else if (!self.navigator.onLine) event.respondWith(Response.redirect('/scan'));
    } else if (pathname.startsWith('/build/assets/')) {
        // Its name changes with what is in it, so a kept one is never old.
        event.respondWith(kept(request).then((found) => found ?? fetch(request)));
    }
});

const kept = (request) => caches.open(KEPT).then((cache) => cache.match(request, { ignoreVary: true }));

/** The page as it is now, or the kept one when nothing good comes in time. */
async function page(request) {
    const mine = await kept('/scan');
    const now = fetch(request);
    if (!mine) return now;
    const good = now.then((answer) => (answer.ok ? answer : mine), () => mine);
    return Promise.race([good, new Promise((resolve) => setTimeout(resolve, PATIENCE, mine))]);
}
