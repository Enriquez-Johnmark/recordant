// W3.2 (D-191): uploads that go on by themselves, whatever page is open.
import assert from 'node:assert/strict';
import { beforeEach, mock, test } from 'node:test';

import { drawnForPage } from './company.ts';
import { file, newWorld, TEXT, until, world } from './testing/upload-world.ts';
import { askBeforeLeaving, currentUploads, onUploads, retryUpload, startUpload, stopUpload, summary, type Upload, uploadsAt, uploadsBelongTo, uploadsElsewhere } from './uploads.ts';

let person = 0;
const states = () => currentUploads().map(({ state }) => state);
const only = () => currentUploads()[0] as Upload;
const asked = () => {
    const event = new Event('beforeunload', { cancelable: true });
    askBeforeLeaving(event as BeforeUnloadEvent);
    return event.defaultPrevented;
};
const one = (state: Upload['state'], loaded = 0): Upload => ({ key: '', name: '', home: '', company: null, state, progress: { loaded, total: 100, resumed: false }, error: null, again: false, id: null });
const signed = () => world.calls.filter((call) => call.endsWith('/parts')).length;
const starts = () => world.calls.filter((call) => call === 'POST /uploads').length;

beforeEach(() => {
    newWorld();
    Object.assign(globalThis, { window: new EventTarget() });
    // Whatever the test before left behind stops with its person.
    person += 1;
    uploadsBelongTo(person);
    mock.timers.reset();
    mock.timers.enable({ apis: ['setTimeout'] });
});

test('a dropped connection is waited for, and only what is missing is sent', async () => {
    world.drops.set(3, 2);
    startUpload(file(), '/inbox');
    await until(() => states()[0] === 'waiting');
    const before = world.sent.length;
    mock.timers.tick(1_999);
    await assert.rejects(until(() => states()[0] !== 'waiting'), /never happened/);
    mock.timers.tick(1);
    await until(() => world.drops.get(3) === 0 && states()[0] === 'waiting');
    mock.timers.tick(4_000);
    await until(() => states()[0] === 'sent');
    assert.equal(world.stored(only().id ?? ''), TEXT);
    assert.equal(starts(), 1);
    assert.equal(world.sent.length, 6);
    assert.ok(before > 0);
});

test('it goes on at once when the device is online again', async () => {
    world.offline = true;
    startUpload(file(), '/inbox');
    await until(() => states()[0] === 'waiting');
    for (let tries = 2; tries < 12; tries += 1) {
        mock.timers.tick(60_000);
        await until(() => world.unheard === tries && states()[0] === 'waiting');
    }
    world.offline = false;
    window.dispatchEvent(new Event('online'));
    await until(() => states()[0] === 'sent');
});

test('storage that refuses again and again is not asked for ever', async () => {
    world.storageSays = 403;
    startUpload(file(), '/inbox');
    for (let tries = 1; tries < 5; tries += 1) {
        await until(() => signed() === tries && states()[0] === 'waiting');
        mock.timers.tick(60_000);
    }
    await until(() => states()[0] === 'failed');
    assert.match(only().error ?? '', /Storage refused a part \(403\)/);
    assert.equal(only().again, true);
    world.storageSays = null;
    retryUpload(only().key);
    await until(() => states()[0] === 'sent');
});

test('an answer that stays is said, and nothing is tried again', async () => {
    world.refusal = { status: 422, body: { errors: { size: ['This file is too large.'] } } };
    startUpload(file(), '/inbox');
    await until(() => states()[0] === 'failed');
    assert.equal(only().error, 'This file is too large.');
    assert.equal(only().again, false);
    assert.equal(world.calls.length, 1);
});

test('three files go at once and the rest take turns', async () => {
    world.hold = new Set([1]);
    for (const name of ['a', 'b', 'c', 'd']) startUpload(file(name, 'short'), '/inbox');
    startUpload(file('a', 'short'), '/inbox');
    assert.deepEqual(states(), ['sending', 'sending', 'sending', 'queued']);
    await until(() => world.atOnce === 3);
    world.hold.clear();
    world.held.get(1)?.();
    await until(() => states().includes('sent') && !states().includes('queued'));
});

test('stopping one drops it at the server too, and the next one starts', async () => {
    world.hold = new Set([1]);
    for (const name of ['a', 'b', 'c', 'd']) startUpload(file(name, 'short'), '/inbox');
    await until(() => world.atOnce === 3);
    const [first] = world.uploads.keys();
    stopUpload(only().key);
    await until(() => world.calls.includes(`DELETE /uploads/${first}`));
    assert.deepEqual(states(), ['sending', 'sending', 'sending']);
    assert.ok(!currentUploads().some(({ name }) => name === 'a'));
});

test('one that has arrived is put away without a word to the server', async () => {
    startUpload(file(), '/inbox');
    await until(() => states()[0] === 'sent');
    stopUpload(only().key);
    assert.deepEqual(states(), []);
    assert.ok(!world.calls.some((call) => call.startsWith('DELETE')));
});

test('someone else on the same tab sees nothing of them', async () => {
    world.hold = new Set([1]);
    startUpload(file(), '/inbox');
    await until(() => world.held.size === 1);
    uploadsBelongTo(person);
    assert.equal(states().length, 1, 'the same person keeps them');
    uploadsBelongTo(null);
    assert.deepEqual(currentUploads(), []);
    world.held.get(1)?.();
    await assert.rejects(until(() => world.calls.some((call) => call.endsWith('/complete'))), /never happened/);
});

test('a page shows its own, in its own company, and the panel the others', async () => {
    drawnForPage({ props: { auth: { company: { id: 'A' } } } });
    startUpload(file(), '/inbox');
    drawnForPage({ props: { auth: { company: { id: 'B' } } } });
    startUpload(file(), '/inbox');
    drawnForPage({});
    const all = currentUploads();
    assert.equal(all.length, 2, 'the same file for two companies is two uploads');
    assert.deepEqual(uploadsAt(all, '/inbox', 'A'), [all[0]]);
    assert.deepEqual(uploadsElsewhere(all, '/inbox', 'A'), [all[1]]);
    assert.deepEqual(uploadsElsewhere(all, '/folders', 'A'), all);
    await until(() => states().every((state) => state === 'sent'));
});

test('the browser asks before the tab closes, while something is on its way', async () => {
    assert.equal(asked(), false);
    startUpload(file(), '/inbox');
    assert.equal(asked(), true);
    await until(() => states()[0] === 'sent');
    assert.equal(asked(), false);
});

test('whoever watches hears of every change until it stops', () => {
    let heard = 0;
    const stop = onUploads(() => {
        heard += 1;
    });
    startUpload(file(), '/inbox');
    assert.ok(heard > 0);
    stop();
    heard = 0;
    stopUpload(only().key);
    assert.equal(heard, 0);
});

test('the panel says in a line how they are', () => {
    assert.equal(summary([one('sending', 43)]), 'Sending 1 file · 43%');
    assert.equal(summary([one('sending', 50), one('queued'), one('sent', 100)]), 'Sending 2 files · 25%');
    assert.equal(summary([one('waiting', 50), one('queued')]), 'Waiting for the connection');
    assert.equal(summary([one('sending'), one('failed')]), '1 file was not sent');
    assert.equal(summary([one('failed'), one('failed')]), '2 files were not sent');
    assert.equal(summary([one('sent')]), '1 file sent');
    assert.equal(summary([one('sent'), one('sent')]), '2 files sent');
});
