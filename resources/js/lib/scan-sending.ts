// Sending the scans that wait on this phone (W15.5, D-252), from the Scan
// page and from every other page of Recordant: whichever is open first once
// there is a connection. A scan leaves the phone only after all of it has
// arrived.
import { anyWaiting, dropScan, type Scan, scanIsKept, scansOf, type Whose } from './scans.ts';
import { currentUploads, onUploads, startUpload } from './uploads.ts';

/** The upload each scan goes with, by the scan's id. */
const sending = new Map<number, string>();
let owner: number | null = null;

export const uploadOf = (scan: Scan) => sending.get(scan.id) ?? null;

/** Send what waits for `whose`, shown on the page at `home`. */
export async function sendScans(whose: Whose, home: string): Promise<void> {
    if (owner !== whose.user) sending.clear();
    owner = whose.user;
    if (!anyWaiting()) return;
    for (const scan of await scansOf(whose)) {
        // Someone who stopped one here is not sent it again by the next page.
        if (sending.has(scan.id)) continue;
        sending.set(scan.id, '');
        alone(`recordant-scan-${scan.id}`, () => send(scan, home)).catch(() => sending.delete(scan.id));
    }
}

async function send(scan: Scan, home: string): Promise<void> {
    if (!(await scanIsKept(scan.id))) return;
    const key = startUpload(new File([scan.bytes], scan.name, { type: scan.type, lastModified: scan.at }), home);
    sending.set(scan.id, key);
    if (await arrived(key)) await dropScan(scan.id);
}

/** Wait until the upload has arrived. One that was stopped has not. */
function arrived(key: string): Promise<boolean> {
    return new Promise((resolve) => {
        const look = () => {
            const upload = currentUploads().find((one) => one.key === key);
            if (upload && upload.state !== 'sent') return;
            off();
            resolve(upload !== undefined);
        };
        const off = onUploads(look);
        look();
    });
}

/** One tab at a time sends a scan; where the browser cannot say, each tries. */
async function alone(name: string, work: () => Promise<void>): Promise<void> {
    if (!('locks' in navigator)) return work();
    return navigator.locks.request(name, { ifAvailable: true }, (lock) => {
        if (!lock) throw new Error('Another tab sends it.');
        return work();
    });
}
