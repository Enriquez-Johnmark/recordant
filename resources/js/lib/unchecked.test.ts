import assert from 'node:assert/strict';
import { test } from 'node:test';
import { heldLine, uncheckedLine, uncheckedMeaning } from './unchecked.ts';

test('a file nobody could check says which kind it is, and never that it is safe', () => {
    assert.equal(uncheckedLine('password'), 'Encrypted');
    assert.equal(uncheckedLine('unfinished'), 'Not fully checked');
    assert.match(uncheckedMeaning('password'), /only with a password.*could not be checked.*admin accepted/);
    assert.match(uncheckedMeaning('unfinished'), /could not be checked.*completely.*admin accepted/);
    assert.match(heldLine('password'), /only with a password/);
    assert.match(heldLine('unfinished'), /too large or packed too deeply/);
});

test('once someone looked inside, nothing says that nobody could', () => {
    assert.match(uncheckedMeaning('password'), /could not be checked/);
    assert.doesNotMatch(uncheckedMeaning('password', true), /could not be checked/);
    assert.match(uncheckedMeaning('unfinished', true), /could not be checked/);
});
