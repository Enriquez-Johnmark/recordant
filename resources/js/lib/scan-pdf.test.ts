// W15.5 (D-252): the PDF a phone makes of its photos.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { pdfOf } from './scan-pdf.ts';

const latin = (bytes: Uint8Array) => Buffer.from(bytes).toString('latin1');
const jpeg = (...bytes: number[]) => new Uint8Array([0xff, 0xd8, ...bytes, 0xff, 0xd9]);

test('every object is where the table says, and nothing is left over', () => {
    const file = latin(pdfOf([{ jpeg: jpeg(1, 2, 3), width: 300, height: 400 }, { jpeg: jpeg(10, 13), width: 800, height: 600 }]));
    const table = Number(/startxref\n(\d+)\n%%EOF\n$/.exec(file)?.[1]);
    assert.equal(file.slice(table, table + 9), 'xref\n0 9\n');
    const starts = [...file.slice(table).matchAll(/(\d{10}) 00000 n \n/g)].map(([, at]) => Number(at));
    assert.equal(starts.length, 8, 'the catalog, the list of pages, and three for each page');
    for (const [at, start] of starts.entries()) assert.equal(file.slice(start, start + 8), `${at + 1} 0 obj\n`);
    assert.match(file, /\/Size 9 \/Root 1 0 R/);
});

test('each photo is in it byte for byte, on a page as long as A4 and of its own shape', () => {
    const photo = jpeg(0, 10, 13, 200, 255);
    const bytes = pdfOf([{ jpeg: photo, width: 300, height: 400 }, { jpeg: jpeg(7), width: 800, height: 600 }]);
    const file = latin(bytes);
    assert.ok(file.includes(`/Length ${photo.length} >>\nstream\n${latin(photo)}\nendstream`));
    assert.deepEqual([...file.matchAll(/MediaBox \[(.*?)\]/g)].map(([, box]) => box), ['0 0 631.50 842.00', '0 0 842.00 631.50']);
    assert.match(file, /\/Count 2 \/Kids \[3 0 R 6 0 R\]/);
    assert.match(file, /\/P 4 0 R >> >> \/Contents 5 0 R/);
    assert.match(file, /\/P 7 0 R >> >> \/Contents 8 0 R/);
    assert.match(file, /\/Length 34 >>\nstream\nq 631\.50 0 0 842\.00 0 0 cm \/P Do Q\nendstream/);
});
