// W2.10 (D-155): what the Trash page says about an item and a delete.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { DELETE_CATEGORIES, foundLine, itemName, itemUrl } from './trash.ts';

test('a Document goes by its title and a Version by its number and Document', () => {
    assert.equal(itemName({ kind: 'document', title: 'Lease contract', number: null }), 'Lease contract');
    assert.equal(itemName({ kind: 'version', title: 'Lease contract', number: 3 }), 'v3 of Lease contract');
    assert.equal(itemUrl({ kind: 'document', id: '01A' }), '/trash/documents/01A');
    assert.equal(itemUrl({ kind: 'version', id: '01B' }), '/trash/versions/01B');
});

test('only a clean-up or mistake is said to be recoverable, for up to 120 days', () => {
    assert.deepEqual(DELETE_CATEGORIES.map((category) => category.value), ['clean_up', 'disposal', 'erasure']);
    for (const { value, hint } of DELETE_CATEGORIES) {
        assert.equal(hint.includes('may be recoverable for up to 120 days'), value === 'clean_up', value);
        assert.equal(hint.includes('can never be recovered'), value !== 'clean_up', value);
    }
});

test('a search in Trash says how many it found', () => {
    assert.deepEqual([0, 1, 1200].map((found) => foundLine(found, ' rent ')), ['0 items in Trash for “rent”', '1 item in Trash for “rent”', '1,200 items in Trash for “rent”']);
});
