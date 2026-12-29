import assert from 'node:assert/strict';
import { test } from 'node:test';
import { pagesSaid, partsOf, readPages, startFrom, writePages } from './splitting.ts';

test('pages are written and said as the server does', () => {
    for (const [written, said] of [
        ['1', 'page 1'],
        ['2-3', 'pages 2 and 3'],
        ['1-4', 'pages 1 to 4'],
        ['1-4,6', 'pages 1 to 4 and 6'],
        ['1,3,5-6,9-200', 'pages 1, 3, 5 and 6 and 9 to 200'],
    ] as const) {
        assert.equal(writePages(readPages(written)), written);
        assert.equal(pagesSaid(readPages(written)), said);
    }
});

test('a split starts from the papers that were found', () => {
    const pages = startFrom(['1-2', '4'], 5);
    assert.deepEqual(pages.filter((page) => page.starts).map((page) => page.page), [1, 4]);
    assert.deepEqual(pages.filter((page) => page.out).map((page) => page.page), [3, 5]);
    // The sheet between two stands with the one before it.
    const parts = partsOf(pages);
    assert.deepEqual(parts.map((part) => part.pages.map((page) => page.page)), [[1, 2, 3], [4, 5]]);
    assert.deepEqual(parts.map((part) => writePages(part.kept)), ['1-2', '4']);
});

test('where none were found every page is in one', () => {
    assert.deepEqual(partsOf(startFrom([], 3)).map((part) => part.kept), [[1, 2, 3]]);
    // A sheet at the front is with the first, which it is left out of.
    assert.deepEqual(partsOf(startFrom(['2-3', '5'], 5)).map((part) => part.kept), [[], [2, 3], [5]]);
});

test('a page left out in the middle does not end a Document', () => {
    const pages = startFrom([], 4).map((page) => (page.page === 2 ? { ...page, out: true } : page));
    assert.deepEqual(partsOf(pages).map((part) => writePages(part.kept)), ['1,3-4']);
});
