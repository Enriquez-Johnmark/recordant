// A made-up server and storage for the tests of the upload (Q7, W3.2): what
// is sent, what is sent again, and what never is.
import assert from 'node:assert/strict';

export const PART = 10;
export type Sent = { part: number; text: string };

/** The server and storage, as the uploader sees them. */
export class World {
    uploads = new Map<string, { name: string; size: number; parts: Map<number, string>; status: string; document: string | null; more: unknown }>();
    calls: string[] = [];
    sent: Sent[] = [];
    /** Parts whose connection drops, and how often. */
    drops = new Map<number, number>();
    /** Parts storage holds back until they are let go. */
    held = new Map<number, () => void>();
    hold = new Set<number>();
    atOnce = 0;
    mostAtOnce = 0;
    refusal: { status: number; body: unknown } | null = null;
    /** Nothing answers. */
    offline = false;
    /** Requests nothing answered. */
    unheard = 0;
    /** What storage says to every part instead of taking it. */
    storageSays: number | null = null;
    /** The company each request named. */
    companies: (string | undefined)[] = [];

    fetch = async (url: string, init: RequestInit = {}): Promise<Response> => {
        const method = init.method ?? 'GET';
        if (this.offline) {
            this.unheard += 1;
            throw new TypeError('Failed to fetch');
        }
        this.calls.push(`${method} ${url}`);
        const headers = init.headers as Record<string, string>;
        assert.equal(headers['X-XSRF-TOKEN'], 'a token=', 'every request carries the token');
        this.companies.push(headers['X-Recordant-Company']);
        if (this.refusal) return Response.json(this.refusal.body, { status: this.refusal.status });
        const body = init.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : {};
        const starts = /^(?:\/documents\/(\w+)\/versions|\/uploads|\/contacts\/\w+\/files|\/imports\/\w+\/files\/\d+|\/portal\/\w+\/requests\/\w+\/files)$/.exec(url);
        if (method === 'POST' && starts) {
            const id = `up${this.uploads.size + 1}`;
            const size = Number(body['size']);
            this.uploads.set(id, { name: String(body['filename']), size, parts: new Map(), status: 'uploading', document: starts[1] ?? null, more: body['folder'] });
            return Response.json({ id, part_size: PART, part_count: Math.ceil(size / PART) });
        }
        const [, id = '', step] = /^(?:\/portal\/\w+)?\/uploads\/(\w+)(?:\/(\w+))?$/.exec(url) ?? [];
        const upload = this.uploads.get(id);
        if (!upload) return Response.json({ message: 'Not found.' }, { status: 404 });
        if (method === 'DELETE') {
            this.uploads.delete(id);
            return Response.json({ id, status: 'aborted' });
        }
        if (step === 'parts') {
            const parts = body['parts'] as number[];
            assert.ok(parts.length <= 10, 'at most ten addresses are asked for at once');
            return Response.json({ parts: parts.map((part) => ({ part, url: `storage/${id}/${part}` })) });
        }
        if (step === 'complete') {
            if (upload.parts.size < Math.ceil(upload.size / PART)) return Response.json({ message: 'Some parts are missing.' }, { status: 409 });
            upload.status = 'scanning';
            return Response.json({});
        }
        return Response.json({ id, status: upload.status, part_size: PART, part_count: Math.ceil(upload.size / PART), uploaded: [...upload.parts.keys()] });
    };

    async put(url: string, blob: Blob): Promise<number | 'dropped'> {
        const [, id = '', part = ''] = url.split('/');
        const number = Number(part);
        this.atOnce += 1;
        this.mostAtOnce = Math.max(this.mostAtOnce, this.atOnce);
        try {
            const text = await blob.text();
            if (this.hold.has(number)) await new Promise<void>((resolve) => this.held.set(number, resolve));
            if (this.offline) return 'dropped';
            if (this.storageSays !== null) return this.storageSays;
            const drops = this.drops.get(number) ?? 0;
            if (drops > 0) {
                this.drops.set(number, drops - 1);
                return 'dropped';
            }
            this.sent.push({ part: number, text });
            this.uploads.get(id)?.parts.set(number, text);
            return 200;
        } finally {
            this.atOnce -= 1;
        }
    }

    /** The file as storage has it. */
    stored(id: string): string {
        return [...(this.uploads.get(id)?.parts ?? [])].toSorted(([a], [b]) => a - b).map(([, text]) => text).join('');
    }
}

export let world: World;
export let saved: Map<string, string>;

class FakeRequest extends EventTarget {
    upload = new EventTarget();
    status = 0;
    #url = '';
    #over = false;

    open(_method: string, url: string) {
        this.#url = url;
    }

    async send(blob: Blob) {
        const answer = await world.put(this.#url, blob);
        if (this.#over) return;
        this.#over = true;
        if (answer !== 'dropped') this.status = answer;
        this.dispatchEvent(new Event(answer === 'dropped' ? 'error' : 'load'));
    }

    abort() {
        this.#over = true;
        this.dispatchEvent(new Event('abort'));
    }
}

export const TEXT = 'abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRS'; // 55 bytes: 6 parts, the last a short one
export const file = (name = 'lease.pdf', text = TEXT) => new File([text], name, { type: 'application/pdf', lastModified: 1 });

/** A new server, storage and browser, with nothing in them. */
export function newWorld(): void {
    world = new World();
    saved = new Map();
    Object.assign(globalThis, {
        fetch: world.fetch,
        XMLHttpRequest: FakeRequest,
        document: { cookie: 'other=1; XSRF-TOKEN=a%20token%3D' },
        localStorage: {
            getItem: (key: string) => saved.get(key) ?? null,
            setItem: (key: string, value: string) => saved.set(key, value),
            removeItem: (key: string) => saved.delete(key),
        },
    });
}

/** Let everything that can happen now happen, until `seen`. */
export async function until(seen: () => boolean): Promise<void> {
    for (let turn = 0; turn < 500; turn += 1) {
        if (seen()) return;
        await new Promise((resolve) => setImmediate(resolve));
    }
    assert.fail('it never happened');
}
