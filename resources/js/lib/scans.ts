// What was photographed on this phone and is not in Recordant yet (W15.5,
// D-252): the pages of the scan being made, and the scans that wait to be
// sent. They are kept in the browser's own database, so that nothing is lost
// when the phone closes the page to make room for its camera. Each belongs to
// one person in one company, and nobody else is shown it.
import { formatStamp } from './format.ts';

/** Who works here, and in which company. */
export type Whose = { user: number; company: string; company_name: string };

type Owned = Whose & { id: number };
/** Bytes, not a Blob: Safari keeps no Blob in a private window. */
export type ScanPage = Owned & { jpeg: ArrayBuffer; width: number; height: number; small: string };
export type Scan = Owned & { name: string; type: string; bytes: ArrayBuffer; pages: number | null; at: number };
type Row = { pages: ScanPage; scans: Scan };
type New<T> = Omit<T, keyof Owned>;

const WHOSE = 'recordant-scan-for';
/** Whether any scan waits, so that no page opens the database for nothing. */
const WAITING = 'recordant-scans-waiting';

/** Who this phone last heard is signed in: without a connection nobody can ask. */
export function knownWhose(): Whose | null {
    try {
        const { user, company, company_name } = JSON.parse(localStorage.getItem(WHOSE) ?? 'null') as Whose;
        return typeof user === 'number' && typeof company === 'string' && typeof company_name === 'string' ? { user, company, company_name } : null;
    } catch {
        return null;
    }
}

export function rememberWhose(whose: Whose): void {
    localStorage.setItem(WHOSE, JSON.stringify(whose));
}

/** `user` is on a page now, or nobody is: the one before them is not shown any more. */
export function scansSeenBy(user: number | null): void {
    if (knownWhose()?.user !== user) localStorage.removeItem(WHOSE);
}

export const anyWaiting = () => localStorage.getItem(WAITING) !== null;

let opened: Promise<IDBDatabase> | null = null;

function database(): Promise<IDBDatabase> {
    opened ??= new Promise((resolve, reject) => {
        const request = indexedDB.open('recordant-scans', 1);
        request.addEventListener('upgradeneeded', () => {
            for (const store of ['pages', 'scans']) request.result.createObjectStore(store, { keyPath: 'id', autoIncrement: true });
        });
        request.addEventListener('success', () => resolve(request.result));
        request.addEventListener('error', () => {
            opened = null;
            reject(request.error);
        });
    });
    return opened;
}

/** Do `work` and wait until the phone has it for good. */
async function kept<T>(stores: (keyof Row)[], mode: IDBTransactionMode, work: (transaction: IDBTransaction) => IDBRequest<T>): Promise<T> {
    const transaction = (await database()).transaction(stores, mode);
    return new Promise((resolve, reject) => {
        const request = work(transaction);
        transaction.addEventListener('complete', () => resolve(request.result));
        // A full phone says so here, not at the request.
        transaction.addEventListener('abort', () => reject(transaction.error ?? request.error));
    });
}

async function of<K extends keyof Row>(store: K, { user, company }: Whose): Promise<Row[K][]> {
    const all = await kept([store], 'readonly', (transaction) => transaction.objectStore(store).getAll() as IDBRequest<Row[K][]>);
    return all.filter((row) => row.user === user && row.company === company);
}

export const pagesOf = (whose: Whose) => of('pages', whose);
export const scansOf = (whose: Whose) => of('scans', whose);

/** The names of the other companies in which `whose` has scans waiting. */
export async function waitingElsewhere({ user, company }: Whose): Promise<string[]> {
    const all = await kept(['scans'], 'readonly', (transaction) => transaction.objectStore('scans').getAll() as IDBRequest<Scan[]>);
    return [...new Set(all.filter((scan) => scan.user === user && scan.company !== company).map((scan) => scan.company_name))];
}

export async function keepPage(whose: Whose, page: New<ScanPage>): Promise<void> {
    await kept(['pages'], 'readwrite', (transaction) => transaction.objectStore('pages').add({ ...page, ...whose }));
}

export async function dropPage(id: number): Promise<void> {
    await kept(['pages'], 'readwrite', (transaction) => transaction.objectStore('pages').delete(id));
}

/** Keep a scan until it is sent. The pages it was made of go in the same moment. */
export async function keepScan(whose: Whose, scan: New<Scan>, from: readonly ScanPage[] = []): Promise<void> {
    await kept(['pages', 'scans'], 'readwrite', (transaction) => {
        for (const { id } of from) transaction.objectStore('pages').delete(id);
        return transaction.objectStore('scans').add({ ...scan, ...whose });
    });
    localStorage.setItem(WAITING, '1');
}

export async function scanIsKept(id: number): Promise<boolean> {
    return (await kept(['scans'], 'readonly', (transaction) => transaction.objectStore('scans').count(id))) > 0;
}

export async function dropScan(id: number): Promise<void> {
    await kept(['scans'], 'readwrite', (transaction) => transaction.objectStore('scans').delete(id));
    if ((await kept(['scans'], 'readonly', (transaction) => transaction.objectStore('scans').count())) === 0) localStorage.removeItem(WAITING);
}

/** What a scan is called before someone gives it a name. */
export function scanName(at: Date): string {
    return `Scan ${formatStamp(at)}`;
}

/** The name of the file: what no computer takes in a name goes. */
export function fileNameOf(typed: string, at: Date): string {
    // oxlint-disable-next-line no-control-regex -- those are what is taken out
    const name = typed.replace(/[\u0000-\u001f\u007f/\\:*?"<>|]+/g, ' ').replace(/\s+/g, ' ').trim().replace(/\.pdf$/i, '').slice(0, 150).trim();
    return `${name || scanName(at)}.pdf`;
}
