// W10.5 (D-228): what a notification says, and the number in the sidebar.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { formatTime } from './format.ts';
import { happened, type Notification, unreadLabel } from './notifications.ts';

const one: Notification = { id: '1', kind: 'filed', by: { kind: 'member', name: 'Pia Lim' }, document: 'D', title: 'Lease', number: null, day: null, at: '2026-12-28T08:00:00Z', new: true };

const today = '2026-12-28';
const when = formatTime(one.at);

test('a notification says who did what', () => {
    assert.equal(happened(one, today), `Pia Lim filed it, ${when}`);
    assert.equal(happened({ ...one, kind: 'version_added', number: 3 }, today), `Pia Lim added v3, ${when}`);
    assert.equal(happened({ ...one, kind: 'version_official', number: 3, by: { kind: 'left' } }, today), `Someone who has left marked v3 Official, ${when}`);
    assert.equal(happened({ ...one, kind: 'version_withdrawn', number: 3 }, today), `Pia Lim withdrew v3, ${when}`);
    assert.equal(happened({ ...one, kind: 'commented' }, today), `Pia Lim commented on it, ${when}`);
    assert.equal(happened({ ...one, kind: 'mentioned' }, today), `Pia Lim mentioned you in a comment, ${when}`);
});

test('a reminder says the day it is of', () => {
    const due = { ...one, kind: 'expiry' as const, by: { kind: 'system' as const } };
    assert.equal(happened({ ...due, day: '2027-01-27' }, today), 'Expires on Jan 27, 2027');
    assert.equal(happened({ ...due, day: today }, today), 'Expires on Dec 28, 2026');
    assert.equal(happened({ ...due, day: '2026-12-27' }, today), 'Expired on Dec 27, 2026');
    assert.equal(happened({ ...due, kind: 'review', day: today }, today), 'To be reviewed on Dec 28, 2026');
});

test('the number stops at 99', () => {
    assert.deepEqual([1, 99, 100].map(unreadLabel), ['1', '99', '99+']);
});
