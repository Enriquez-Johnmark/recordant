// W15.4 (D-220): a ZIP file is read in the browser, from the same files our
// own writer and other programs make.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { deflateRawSync } from 'node:zlib';

import { crc32, entries, NotAZip } from './zip-reader.ts';

const bytes = (text: string) => new TextEncoder().encode(text);

type Made = { name: string | Uint8Array; text: string; packed?: boolean; flags?: number; method?: number; says?: Partial<{ size: number; crc: number }>; large?: boolean };

/** `length` bytes, with each number at its place in its size. */
const record = (length: number, fields: [number, 2 | 4 | 8, number][]) => {
    const view = new DataView(new ArrayBuffer(length));
    for (const [where, size, value] of fields) {
        if (size === 2) view.setUint16(where, value, true);
        else if (size === 4) view.setUint32(where, value, true);
        else view.setBigUint64(where, BigInt(value), true);
    }
    return new Uint8Array(view.buffer);
};

/** A ZIP file as programs write it, with what is asked for made wrong. */
function zip(files: Made[], { comment = '', large = false, before = '' } = {}): Blob {
    const parts: Uint8Array[] = [bytes(before)];
    let at = parts[0]?.length ?? 0;
    const add = (part: Uint8Array) => {
        parts.push(part);
        at += part.length;
    };
    const listed: Uint8Array[] = [];
    for (const file of files) {
        const name = typeof file.name === 'string' ? bytes(file.name) : file.name;
        const plain = bytes(file.text);
        const data = file.packed ? new Uint8Array(deflateRawSync(plain)) : plain;
        const method = file.method ?? (file.packed ? 8 : 0);
        const [crc, size] = [file.says?.crc ?? crc32(plain), file.says?.size ?? plain.length];
        const local = at;
        // The local extra is often longer than the one in the list.
        add(record(30, [[0, 4, 0x04034b50], [8, 2, method], [26, 2, name.length], [28, 2, 5]]));
        add(name);
        add(new Uint8Array(5));
        add(data);
        const other = record(8, [[0, 2, 0x5455], [2, 2, 4]]);
        const extra = file.large ? [other, record(28, [[0, 2, 1], [2, 2, 24], [4, 8, size], [12, 8, data.length], [20, 8, local]])] : [other];
        const extras = extra.reduce((sum, one) => sum + one.length, 0);
        const where = (value: number) => (file.large ? 0xffffffff : value);
        listed.push(record(46, [[0, 4, 0x02014b50], [8, 2, file.flags ?? 0], [10, 2, method], [16, 4, crc], [20, 4, where(data.length)], [24, 4, where(size)], [28, 2, name.length], [30, 2, extras], [32, 2, 2], [42, 4, where(local)]]), name, ...extra, bytes('hi'));
    }
    const start = at;
    for (const part of listed) add(part);
    const length = at - start;
    if (large) {
        const here = at;
        add(record(56, [[0, 4, 0x06064b50], [4, 8, 44], [32, 8, files.length], [40, 8, length], [48, 8, start]]));
        add(record(20, [[0, 4, 0x07064b50], [8, 8, here]]));
    }
    add(record(22, [[0, 4, 0x06054b50], [10, 2, large ? 0xffff : files.length], [12, 4, large ? 0xffffffff : length], [16, 4, large ? 0xffffffff : start], [20, 2, comment.length]]));
    add(bytes(comment));
    return new Blob(parts as BlobPart[]);
}

const read = async (file: Blob) => Promise.all((await entries(file, 100)).map(async ({ path, size, open }) => [path, size, await (await open()).text()]));
const failing = async (file: Blob) => {
    const [one] = await entries(file, 100);
    assert.ok(one);
    return one.open();
};

test('every file in it is read, packed or not, and folders are none', async () => {
    const long = 'Lease of the Makati office. '.repeat(5000);
    const files = [{ name: 'Scans/', text: '' }, { name: 'Scans/Lease.txt', text: long, packed: true }, { name: 'Peñafrancia.txt', text: 'señor' }, { name: 'Scans\\Old\\Empty.txt', text: '', packed: true }];
    const expected = [['Scans/Lease.txt', long.length, long], ['Peñafrancia.txt', 6, 'señor'], ['Scans/Old/Empty.txt', 0, '']];
    assert.deepEqual(await read(zip(files)), expected);
    // With a comment that looks like an end, and with 64-bit records.
    assert.deepEqual(await read(zip(files, { comment: 'made by PK\u0005 today' })), expected);
    assert.deepEqual(await read(zip(files.map((file) => ({ ...file, large: true })), { large: true })), expected);
});

test('an older name that is no UTF-8 is still a name', async () => {
    const name = Uint8Array.from([...bytes('Pe'), 0xf1, ...bytes('a.txt')]);
    assert.deepEqual(await read(zip([{ name, text: 'x' }])), [['Peña.txt', 1, 'x']]);
});

test('what is no ZIP file, or not all of one, says so', async () => {
    const whole = zip([{ name: 'a.txt', text: 'text', packed: true }]);
    for (const wrong of [new Blob([]), new Blob(['a letter, not a ZIP file at all']), whole.slice(0, whole.size - 30), whole.slice(20)]) {
        await assert.rejects(entries(wrong, 100), NotAZip);
    }
    const many = Array.from({ length: 9 }, (_, n) => ({ name: `${n}.txt`, text: '' }));
    await assert.rejects(entries(zip(many), 2), /too many files/);
    assert.equal((await entries(zip(many.slice(0, 8)), 2)).length, 8);
});

test('a damaged or locked file in it fails alone', async () => {
    const text = 'the same words again and again '.repeat(20);
    await assert.rejects(failing(zip([{ name: 'a', text, packed: true, says: { crc: 1 } }])), /damaged/);
    // It would fill the computer: it holds more than it says.
    await assert.rejects(failing(zip([{ name: 'a', text, packed: true, says: { size: 3 } }])), /damaged/);
    await assert.rejects(failing(zip([{ name: 'a', text, packed: true, says: { size: 9999 } }])), /damaged/);
    await assert.rejects(failing(zip([{ name: 'a', text, flags: 1 }])), /password/);
    await assert.rejects(failing(zip([{ name: 'a', text, method: 14 }])), /can’t read/);
    await assert.rejects(failing(zip([{ name: 'a', text, method: 8 }])), /damaged/);
});

test('the checksum is the one everyone uses', () => {
    assert.equal(crc32(bytes('123456789')), 0xcbf43926);
    assert.equal(crc32(bytes('6789'), crc32(bytes('12345'))), 0xcbf43926);
});
