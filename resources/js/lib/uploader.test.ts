// Q7 (D-171): the resumable upload (D-122 criterion 1) against a made-up
// server and storage: what is sent, what is sent again, and what never is.
import assert from 'node:assert/strict';
import { beforeEach, test } from 'node:test';

import { drawnForPage } from './company.ts';
import { file, newWorld, PART, saved, TEXT, until, world } from './testing/upload-world.ts';
import { cancelUpload, Dropped, uploadFile, type UploadProgress } from './uploader.ts';

const send = (of: File, document: string | null = null, signal = new AbortController().signal) => {
    const seen: UploadProgress[] = [];
    return { seen, done: uploadFile(of, (progress) => seen.push(progress), signal, document ? { url: `/documents/${document}/versions` } : null) };
};
const starts = () => world.calls.filter((call) => call === 'POST /uploads').length;
const asked = () => world.calls.filter((call) => call.endsWith('/parts')).length;

beforeEach(newWorld);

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

test('a file sent in the client portal is found there and nowhere else', async () => {
    const to = { url: '/portal/acme/requests/r1/files', base: '/portal/acme/uploads' };
    const sent = () => uploadFile(file(), () => {}, new AbortController().signal, to);
    world.drops.set(1, 1);
    await assert.rejects(sent());
    assert.equal(world.stored(await sent()), TEXT);
    assert.equal(world.uploads.size, 1, 'it went on');
    world.drops.set(1, 1);
    await assert.rejects(sent());
    await cancelUpload(file(), to, {});
    assert.equal(world.calls.at(-1), 'DELETE /portal/acme/uploads/up2');
    assert.ok(world.calls.every((call) => call.includes(' /portal/acme/')), world.calls.join(', '));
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

test('without a signal the upload it had begun is kept, and goes on later', async () => {
    world.drops.set(6, 1);
    await assert.rejects(send(file()).done, Dropped);
    world.offline = true;
    await assert.rejects(send(file()).done, (error) => error instanceof Dropped && !error.answered);
    world.offline = false;
    await send(file()).done;
    assert.equal(starts(), 1);
});

test('what may pass is told apart from an answer that stays', async () => {
    const refusals: [number, boolean][] = [[503, true], [429, true], [500, true], [422, false], [409, false], [401, false]];
    for (const [status, passes] of refusals) {
        world.refusal = { status, body: null };
        await assert.rejects(send(file()).done, (error) => error instanceof Dropped === passes && (!passes || (error as Dropped).answered), `${status}`);
    }
    world.refusal = null;
    world.storageSays = 403;
    await assert.rejects(send(file()).done, (error) => error instanceof Dropped && error.answered);
});

test('a part that says nothing for a minute has dropped', async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    world.hold = new Set([1, 2, 3, 4, 5, 6]);
    const { done } = send(file());
    const refused = assert.rejects(done, Dropped);
    await until(() => world.held.size === 3);
    t.mock.timers.tick(60_000);
    await refused;
});

test('an upload stays in the company it was started in', async () => {
    drawnForPage({ props: { auth: { company: { id: 'A' } } } });
    world.hold = new Set([1]);
    const { done } = send(file());
    await until(() => world.held.size === 1);
    drawnForPage({ props: { auth: { company: { id: 'B' } } } });
    world.held.get(1)?.();
    await done;
    drawnForPage({});
    assert.ok(world.companies.length > 2);
    assert.deepEqual(new Set(world.companies), new Set(['A']));
});
