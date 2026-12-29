import assert from 'node:assert/strict';
import { test } from 'node:test';
import { canDo, canEnd, type Connection, lasting, madeLine, usedLine } from './connections.ts';

const connection = (more: Partial<Connection> = {}): Connection => ({
    id: '1', name: 'Ledger app', by: 'Maria Santos', own: false, scopes: 'read', key_end: 'x4Qz', made_at: '2026-12-01T01:00:00Z',
    expires_at: '2027-03-01T01:00:00Z', last_used_at: null, state: 'works', ended_at: null, ended_by: null,
    told_at: null, told_of: null, answered: null, answered_at: null, failing_since: null, told_no_more_at: null, ...more,
});

test('what it can do is one sentence, in one order', () => {
    assert.equal(canDo('read'), 'Can read.');
    assert.equal(canDo('send,read'), 'Can read and send files.');
    assert.equal(canDo('read,download,write,send'), 'Can read, download files, add and change records and send files.');
});

test('who made it, and how long its key works', () => {
    assert.equal(madeLine(connection()), 'Made by Maria Santos on Dec 1, 2026. Its key works until Mar 1, 2027.');
    assert.equal(madeLine(connection({ own: true, state: 'expired' })), 'Made by you on Dec 1, 2026. Its key stopped working on Mar 1, 2027.');
    assert.equal(madeLine(connection({ by: null, state: 'ended', ended_at: '2026-12-31T17:00:00Z', ended_by: 'Demo' })), 'Made by someone who left on Dec 1, 2026. Ended on Jan 1, 2027 by Demo.');
});

test('one whose key could still be used can be ended', () => {
    assert.deepEqual((['works', 'idle', 'expired', 'ended'] as const).map((state) => canEnd(connection({ state }))), [true, true, false, false]);
});

test('when it was last used, and how long one can last', () => {
    assert.equal(usedLine(connection()), 'Never used.');
    assert.match(usedLine(connection({ last_used_at: '2026-12-29T01:30:00Z' })), /^Last used .*29.*09:30.*\.$/);
    assert.deepEqual([90, 365].map(lasting), ['90 days', '1 year']);
});
