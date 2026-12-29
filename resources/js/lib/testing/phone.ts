// A made-up phone for the tests of the scans it keeps (W15.5): the part of
// the browser's own database that `lib/scans.ts` uses, and locks.

type Row = { id: number };
class Asked extends EventTarget {
    result: unknown;
    error: Error | null = null;
}

export const phone = { stores: new Map<string, Map<number, Row>>(), next: 1, full: false, locked: new Set<string>() };

const soon = (work: () => void) => setImmediate(work);

const answer = (work: () => unknown) => Object.assign(new Asked(), { result: work() });

function store(name: string) {
    const rows = () => phone.stores.get(name) ?? new Map<number, Row>();
    return {
        add: (row: object) => answer(() => {
            if (phone.full) return undefined;
            const id = phone.next++;
            rows().set(id, structuredClone({ ...row, id }));
            return id;
        }),
        delete: (id: number) => answer(() => void rows().delete(id)),
        getAll: () => answer(() => structuredClone([...rows().values()])),
        count: (id?: number) => answer(() => (id === undefined ? rows().size : Number(rows().has(id)))),
    };
}

export function newPhone(): void {
    Object.assign(phone, { stores: new Map([['pages', new Map()], ['scans', new Map()]]), next: 1, full: false, locked: new Set() });
    const transaction = () => {
        const over = Object.assign(new EventTarget(), { error: null as Error | null, objectStore: store });
        soon(() => {
            if (phone.full) over.error = new Error('QuotaExceededError');
            over.dispatchEvent(new Event(phone.full ? 'abort' : 'complete'));
        });
        return over;
    };
    const open = () => {
        const request = Object.assign(new Asked(), { result: { transaction, createObjectStore: () => {} } });
        soon(() => {
            request.dispatchEvent(new Event('upgradeneeded'));
            request.dispatchEvent(new Event('success'));
        });
        return request;
    };
    Object.assign(globalThis, { indexedDB: { open } });
    Object.defineProperty(globalThis, 'navigator', {
        configurable: true,
        value: { locks: { request: async (name: string, _how: unknown, work: (lock: object | null) => unknown) => work(phone.locked.has(name) ? null : {}) } },
    });
}
