// W2.12 (D-160): the saved filters above a Folder's list.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { Asked } from './folder-list.ts';
import { audience, isButton, isSaved, type SavedFilter } from './saved-filters.ts';

const mine: SavedFilter = {
    id: '01A', name: 'My leases', shared: false, shared_by: null, can_change: true, asked: {} as Asked, active: false, count: 2, outdated: false,
};

test('a counted filter is a button, and so is the open one, but never one that is out of date', () => {
    assert.equal(isButton(mine), true);
    assert.equal(isButton({ ...mine, count: 0 }), true);
    assert.equal(isButton({ ...mine, count: null }), false);
    assert.equal(isButton({ ...mine, count: null, active: true }), true);
    assert.equal(isButton({ ...mine, count: null, active: true, outdated: true }), false);
    assert.equal(isSaved({ ...mine, id: null }), false);
});

test('each saved filter says who sees it', () => {
    assert.equal(audience(mine), 'Only you can see it');
    assert.equal(audience({ ...mine, shared: true }), 'Shared with everyone');
    assert.equal(audience({ ...mine, shared: true, shared_by: 'Ben Cruz' }), 'Shared by Ben Cruz');
});
