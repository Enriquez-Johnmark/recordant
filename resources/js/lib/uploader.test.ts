// Q7 (D-171): the resumable upload (D-122 criterion 1) against a made-up
// server and storage: what is sent, what is sent again, and what never is.
import assert from 'node:assert/strict';
import { beforeEach, test } from 'node:test';

import { uploadFile, type UploadProgress } from './uploader.ts';

const PART = 10;
type Sent = { part: number; text: string };

/** The server and storage, as the uploader sees them. */
class World {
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

    fetch = async (url: string, init: RequestInit = {}): Promise<Response> => {
        const method = init.method ?? 'GET';
        this.calls.push(`${method} ${url}`);
        const headers = init.headers as Record<string, string>;
        assert.equal(headers['X-XSRF-TOKEN'], 'a token=', 'every request carries the token');
        if (this.refusal) return Response.json(this.refusal.body, { status: this.refusal.status });
        const body = init.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : {};
        const starts = /^(?:\/documents\/(\w+)\/versions|\/uploads|\/contacts\/\w+\/files)$/.exec(url);
        if (method === 'POST' && starts) {
            const id = `up${this.uploads.size + 1}`;
            const size = Number(body['size']);
            this.uploads.set(id, { name: String(body['filename']), size, parts: new Map(), status: 'uploading', document: starts[1] ?? null, more: body['folder'] });
            return Response.json({ id, part_size: PART, part_count: Math.ceil(size / PART) });
        }
        const [, id = '', step] = /^\/uploads\/(\w+)(?:\/(\w+))?$/.exec(url) ?? [];
        const upload = this.uploads.get(id);
        if (!upload) return Response.json({ message: 'Not found.' }, { status: 404 });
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

let world: World;
let saved: Map<string, string>;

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

const TEXT = 'abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRS'; // 55 bytes: 6 parts, the last a short one
const file = (name = 'lease.pdf', text = TEXT) => new File([text], name, { type: 'application/pdf', lastModified: 1 });
const send = (of: File, document: string | null = null, signal = new AbortController().signal) => {
    const seen: UploadProgress[] = [];
    return { seen, done: uploadFile(of, (progress) => seen.push(progress), signal, document ? { url: `/documents/${document}/versions` } : null) };
};
const starts = () => world.calls.filter((call) => call === 'POST /uploads').length;

beforeEach(() => {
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
});

test('a file arrives whole, three parts at a time, and is forgotten once it has', async () => {
    const { seen, done } = send(file());
    const id = await done;
    assert.equal(world.stored(id), TEXT);
    assert.equal(world.sent.length, 6);
    assert.equal(world.mostAtOnce, 3);
    assert.equal(world.uploads.get(id)?.status, 'scanning');
    assert.deepEqual(seen.at(-1), { loaded: 55, total: 55, resumed: false });
    assert.equal(saved.size, 0);
});

test('after a dropped part only what is missing is sent again', async () => {
    world.drops.set(3, 1);
    await assert.rejects(send(file()).done, /The connection to storage dropped/);
    const [id = ''] = world.uploads.keys();
    assert.equal(world.uploads.get(id)?.status, 'uploading', 'it is not finished');
    const first = world.sent.map(({ part }) => part);
    assert.ok(first.length > 0 && !first.includes(3));

    world.sent = [];
    const { seen, done } = send(file());
    assert.equal(await done, id, 'the same upload goes on');
    assert.equal(starts(), 1);
    assert.deepEqual(world.sent.map(({ part }) => part).toSorted(), [1, 2, 3, 4, 5, 6].filter((part) => !first.includes(part)));
    assert.equal(world.stored(id), TEXT);
    assert.deepEqual(seen[0], { loaded: first.length * PART, total: 55, resumed: true });
    assert.equal(saved.size, 0);
});

test('parts already on their way finish when another drops, and no new one starts', async () => {
    world.hold = new Set([1, 2]);
    world.drops.set(3, 1);
    const { done } = send(file());
    const refused = assert.rejects(done, /dropped/);
    while (world.held.size < 2) await new Promise((resolve) => setImmediate(resolve));
    await new Promise((resolve) => setTimeout(resolve, 5));
    for (const letGo of world.held.values()) letGo();
    await refused;
    assert.deepEqual(world.sent.map(({ part }) => part).toSorted(), [1, 2]);
});

test('addresses are asked for ten at a time, and for no more after a dropped part', async () => {
    const long = TEXT + TEXT + TEXT; // 17 parts
    const asked = () => world.calls.filter((call) => call.endsWith('/parts')).length;
    world.drops.set(10, 1);
    await assert.rejects(send(file('long.pdf', long)).done, /dropped/);
    assert.equal(asked(), 1);
    assert.ok(world.sent.every(({ part }) => part < 10));

    const id = await send(file('long.pdf', long)).done;
    assert.equal(world.stored(id), long);
    world.calls = [];
    assert.equal(world.stored(await send(file('new.pdf', long)).done), long);
    assert.equal(asked(), 2);
});

test('an upload that is over is not sent again', async () => {
    world.drops.set(1, 1);
    await assert.rejects(send(file()).done);
    const [id = ''] = world.uploads.keys();
    Object.assign(world.uploads.get(id) ?? {}, { status: 'scanning' });
    world.sent = [];
    assert.equal(await send(file()).done, id);
    assert.deepEqual(world.sent, []);
    assert.equal(saved.size, 0);
});

test('one the server no longer knows starts over', async () => {
    world.drops.set(1, 1);
    await assert.rejects(send(file()).done);
    world.uploads.clear();
    assert.equal(world.stored(await send(file()).done), TEXT);
    assert.equal(starts(), 2);
});

test('the same file for a Document is another upload', async () => {
    world.drops.set(1, 1);
    await assert.rejects(send(file()).done);
    const id = await send(file(), 'doc1').done;
    assert.equal(world.uploads.get(id)?.document, 'doc1');
    assert.equal(world.stored(id), TEXT);
    assert.equal(saved.size, 1, 'the one for the Inbox can still go on');
});

test('stopping it stops what is being sent, and it can go on later', async () => {
    world.hold = new Set([1, 2, 3, 4, 5, 6]);
    const stop = new AbortController();
    const { done } = send(file(), null, stop.signal);
    const refused = assert.rejects(done, { name: 'AbortError' });
    while (world.held.size < 3) await new Promise((resolve) => setImmediate(resolve));
    stop.abort();
    await refused;
    assert.ok(!world.calls.some((call) => call.endsWith('/complete')));
    assert.equal(saved.size, 1);
});

test('a refusal says why, and nothing is sent', async () => {
    world.refusal = { status: 422, body: { message: 'Wrong.', errors: { size: ['This file is too large.'] } } };
    await assert.rejects(send(file()).done, /^Error: This file is too large\.$/);
    world.refusal = { status: 409, body: { message: 'Reload the page to continue.' } };
    await assert.rejects(send(file()).done, /Reload the page/);
    world.refusal = { status: 500, body: null };
    await assert.rejects(send(file()).done, /The server answered 500/);
    assert.deepEqual(world.sent, []);
});

const attach = (folder: string) => uploadFile(file(), () => {}, new AbortController().signal, { url: '/contacts/c1/files', more: { document_type: 't1', folder } });

test('a file for a Contact says where it is filed, and another choice is another upload', async () => {
    world.drops.set(6, 1);
    await assert.rejects(attach('f1'), /dropped/);
    const again = await attach('f1');
    assert.equal(again, 'up1', 'the same choice carries on');
    assert.equal(world.uploads.get(again)?.more, 'f1');

    world.drops.set(6, 1);
    await assert.rejects(attach('f1'), /dropped/);
    const other = await attach('f2');
    assert.equal(world.uploads.get(other)?.more, 'f2', 'never filed where it was not sent');
    assert.equal(world.uploads.size, 3);
});
