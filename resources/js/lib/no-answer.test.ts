import assert from 'node:assert/strict';
import { test } from 'node:test';
import { isOurAnswer, unanswered } from './no-answer.ts';

test('an answer of ours is told from one of something in front of it', () => {
    assert.equal(isOurAnswer({ 'x-inertia': 'true', 'content-type': 'application/json' }), true);
    assert.equal(isOurAnswer({ 'content-type': 'text/html' }), false);
});

test('what is too large is not tried again as it is', () => {
    assert.match(unanswered(413), /Send less/);
    for (const status of [429, 500, 502, 503]) assert.match(unanswered(status), /Try again in a moment/);
});
