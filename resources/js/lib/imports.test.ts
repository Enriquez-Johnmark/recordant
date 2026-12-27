// W15.4 (D-220): what an import sends, and how it carries on.
import assert from 'node:assert/strict';
import { beforeEach, mock, test } from 'node:test';

import { askBeforeStopping, becameLine, type Chosen, currentImport, detailsOf, detailsTemplate, filesOf, fromFolder, importBelongsTo, importState, onImport, type Sending, sendImport, sendingLine, stopSending } from './imports.ts';
import { newWorld, until, world } from './testing/upload-world.ts';

const inFolder = (path: string, text = 'x') => Object.defineProperty(new File([text], path.split('/').at(-1) ?? ''), 'webkitRelativePath', { value: path });
const chosen = (path: string, text = 'some text'): Chosen => ({ path, size: text.length, open: () => Promise.resolve(new File([text], path, { lastModified: 1 })) });
const wanted = (path: string, number: number, size = 9) => ({ number, path, size });
const starts = () => world.calls.filter((call) => call.startsWith('POST /imports/')).map((call) => call.replace('POST /imports/im1/files/', ''));
const asked = () => {
    const event = new Event('beforeunload', { cancelable: true });
    askBeforeStopping(event as BeforeUnloadEvent);
    return event.defaultPrevented;
};

let person = 0;
beforeEach(() => {
    newWorld();
    Object.assign(globalThis, { window: new EventTarget() });
    person += 1;
    importBelongsTo(person);
    stopSending();
    mock.timers.reset();
    mock.timers.enable({ apis: ['setTimeout'] });
});

test('what a computer keeps for itself is passed over, and the folder itself is no part of a path', () => {
    const paths = ['Scans/.DS_Store', 'Scans/2024/Lease.pdf', 'Scans/2024/~$Lease.docx', 'Scans/Thumbs.db', 'Scans/2024/desktop.ini', 'Scans/__MACOSX/2024/x.pdf', 'Scans/._Bill.pdf', 'Scans/Pen\u0303a.pdf'];
    const { name, files, passed } = fromFolder(paths.map((path) => inFolder(path)));
    assert.equal(name, 'Scans');
    assert.deepEqual(files.map(({ path }) => path), ['2024/Lease.pdf', 'Peña.pdf']);
    assert.equal(passed, 6);
    // Without one folder around everything, a path is whole.
    assert.deepEqual(fromFolder([inFolder('A/x.pdf'), inFolder('B/x.pdf')]).files.map(({ path }) => path), ['A/x.pdf', 'B/x.pdf']);
    assert.deepEqual(fromFolder([inFolder('x.pdf')]).files.map(({ path }) => path), ['x.pdf']);
});

test('the list to fill in opens in a spreadsheet as it is', async () => {
    const list = await detailsTemplate([chosen('2024/The "big" one, signed.pdf'), chosen('=1+1.pdf')], ['File', 'Title', 'Status']).arrayBuffer();
    assert.equal(new TextDecoder('utf-8', { ignoreBOM: true }).decode(list), '\uFEFF"File","Title","Status"\r\n"2024/The ""big"" one, signed.pdf",,\r\n"./=1+1.pdf",,\r\n');
    assert.equal(await detailsOf(new Blob(['File\nPen\u0303a.pdf'])), 'File\nPeña.pdf');
    await assert.rejects(detailsOf(new Blob([Uint8Array.from([0x50, 0xf1])])), /UTF-8/);
    await assert.rejects(detailsOf(new Blob(['\uFEFF \r\n'])), /empty/);
});

test('each file that is wanted is sent, a few at a time, under its number', async () => {
    const seen: (Sending | null)[] = [];
    const off = onImport(() => seen.push(currentImport()));
    const names = Array.from({ length: 9 }, (_, n) => `Box/${n}.pdf`);
    // The server took the space away; a Mac wrote it another way.
    const missing = sendImport('im1', [...names.map((name, n) => wanted(name, n + 1)), wanted('Pen\u0303a/a.pdf', 10), wanted('gone.pdf', 11), wanted('changed.pdf', 12, 8)], [...names.map((name) => chosen(name.toUpperCase())), chosen('Peña/ a.pdf'), chosen('changed.pdf'), chosen('not wanted.pdf')]);
    assert.equal(missing, 2);
    assert.ok(asked());
    await until(() => currentImport()?.state === 'done');
    assert.deepEqual(starts().toSorted((a, b) => Number(a) - Number(b)), ['1', '2', '3', '4', '5', '6', '7', '8', '9', '10']);
    assert.deepEqual([currentImport()?.sent, currentImport()?.total, currentImport()?.failed], [10, 10, []]);
    assert.ok(!asked());
    assert.ok(seen.length > 10);
    off();
    stopSending();
    assert.equal(currentImport(), null);
});

test('no more than four are on their way at once', async () => {
    world.hold.add(1);
    sendImport('im1', Array.from({ length: 9 }, (_, n) => wanted(`${n}`, n + 1)), Array.from({ length: 9 }, (_, n) => chosen(`${n}`)));
    await until(() => world.atOnce === 4);
    assert.equal(starts().length, 4);
    // Someone else signs in: it stops, and nothing more is sent.
    importBelongsTo(-1);
    assert.equal(currentImport(), null);
    for (const go of world.held.values()) go();
    await until(() => world.uploads.size === 0);
    assert.equal(starts().length, 4);
});

test('a lost connection is waited for, and a file that is refused stops no other', async () => {
    world.drops.set(1, 1);
    const broken: Chosen = { path: 'b', size: 9, open: () => Promise.reject(new Error('This ZIP file is damaged.')) };
    sendImport('im1', [wanted('a', 1), wanted('b', 2)], [chosen('a'), broken]);
    await until(() => currentImport()?.state === 'waiting');
    assert.match(sendingLine(currentImport() as Sending), /^Waiting for the connection/);
    mock.timers.tick(2_000);
    await until(() => currentImport()?.state === 'done');
    assert.equal(currentImport()?.sent, 1);
    assert.deepEqual(currentImport()?.failed, [{ path: 'b', why: 'This ZIP file is damaged.' }]);
    assert.equal(sendingLine(currentImport() as Sending), '1 file was not sent');
});

test('another folder sends nothing', () => {
    assert.equal(sendImport('im1', [wanted('a', 1), wanted('b', 2)], [chosen('c')]), 2);
    assert.equal(currentImport(), null);
    assert.ok(!asked());
});

test('how it is said', () => {
    const now: Sending = { id: 'im1', company: null, total: 2000, sent: 1200, state: 'sending', failed: [] };
    assert.equal(sendingLine(now), '1,200 of 2,000 files sent');
    assert.equal(sendingLine({ ...now, state: 'done', failed: [{ path: 'a', why: '' }, { path: 'b', why: '' }] }), '2 files were not sent');
    assert.deepEqual([filesOf(1), filesOf(1500)], ['1 file', '1,500 files']);
    const lines = [['left_out', 'empty'], ['left_out', 'too_large'], ['not_sent', null], ['held', 'password'], ['refused', 'It is a program.'], ['refused', null], ['inbox', null], ['filed', null]] as const;
    assert.deepEqual(lines.map(([state, reason]) => becameLine({ state, reason })), ['Left out: the file is empty.', 'Left out: the file is too large.', 'Not sent before the import ended.', 'Waits for an admin to decide.', 'Refused: It is a program.', 'Refused.', 'Waits in the Inbox.', 'Filed.']);
    assert.deepEqual([[true, 1, 1], [true, 0, 1], [false, 0, 0], [false, 1, 0]].map(([open, to_send, checking]) => importState({ open: open as boolean, to_send: to_send as number, checking: checking as number })), ['Not all sent', 'Being checked', 'Done', 'Done']);
});
