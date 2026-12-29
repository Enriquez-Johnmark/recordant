import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Connection } from './connections.ts';
import { answerLine, canBeTold, EVENTS, toldLine } from './webhooks.ts';

const one: Connection = {
    id: 'a', name: 'Accounting', by: 'Ana', own: true, scopes: 'read,write', key_end: 'abcd', made_at: '2026-12-29T01:00:00Z', expires_at: '2027-03-29T01:00:00Z',
    last_used_at: null, state: 'works', ended_at: null, ended_by: null, told_at: null, told_of: null, answered: null, answered_at: null, failing_since: null, told_no_more_at: null,
};
const told = { ...one, told_at: 'https://books.example.com/hook', told_of: 'document.filed' };

test('only the maker of one that works and can read chooses what it is told', () => {
    assert.equal(canBeTold(one), true);
    assert.equal(canBeTold({ ...one, own: false }), false);
    assert.equal(canBeTold({ ...one, state: 'idle' }), false);
    assert.equal(canBeTold({ ...one, scopes: 'write,send' }), false);
});

test('it says where one is told, and of how much', () => {
    assert.equal(toldLine(one), null);
    assert.equal(toldLine(told), 'Told of 1 kind of change at https://books.example.com/hook');
    assert.match(toldLine({ ...told, told_of: 'document.filed,contact.added' }) ?? '', /^Told of 2 kinds of changes at/);
});

test('it says how the last message went', () => {
    assert.equal(answerLine(told), null);
    const asked = { ...told, answered: 204, answered_at: '2026-12-29T02:00:00Z' };
    assert.match(answerLine(asked) ?? '', /^It last took a message /);
    const failing = { ...asked, answered: 500, failing_since: '2026-12-29T01:30:00Z' };
    assert.match(answerLine(failing) ?? '', /^Nothing got through since .*: it answered with error 500\./);
    assert.match(answerLine({ ...failing, answered: 0 }) ?? '', /it did not answer/);
    assert.match(answerLine({ ...failing, told_no_more_at: '2026-12-31T01:30:00Z' }) ?? '', /^We stopped telling it /);
});

test('every kind of change is offered once', () => {
    const names = EVENTS.flatMap(({ events }) => events.map((event) => event.name));
    assert.equal(new Set(names).size, 17);
});
