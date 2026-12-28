// W10.5 (D-228): what a notification says, and the number in the sidebar.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { happened, type Notification, unreadLabel } from './notifications.ts';

const one: Notification = { id: '1', kind: 'filed', by: { kind: 'member', name: 'Pia Lim' }, document: 'D', title: 'Lease', number: null, at: '2026-12-28T08:00:00Z', new: true };

test('a notification says who did what', () => {
    assert.equal(happened(one), 'Pia Lim filed it');
    assert.equal(happened({ ...one, kind: 'version_added', number: 3 }), 'Pia Lim added v3');
    assert.equal(happened({ ...one, kind: 'version_official', number: 3, by: { kind: 'left' } }), 'Someone who has left marked v3 Official');
    assert.equal(happened({ ...one, kind: 'version_withdrawn', number: 3 }), 'Pia Lim withdrew v3');
});

test('the number stops at 99', () => {
    assert.deepEqual([1, 99, 100].map(unreadLabel), ['1', '99', '99+']);
});
