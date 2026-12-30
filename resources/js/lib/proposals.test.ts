import assert from 'node:assert/strict';
import { test } from 'node:test';
import { foundNothing, type Proposed, whyNothing } from './proposals.ts';

const nothing: Proposed = { document_date: null, amount: null, reference: null, supplier: null, tin: null };

test('it says when nothing was found', () => {
    assert.equal(foundNothing(nothing), true);
    assert.equal(foundNothing({ ...nothing, tin: { value: '12345678900000', page: 1 } }), false);
});

test('each reason is said in words of its own, and one that is new too', () => {
    const reasons = ['off', 'confidential', 'no_text', 'limit', 'refused', 'file', 'no_reply', 'unusable'];
    assert.equal(new Set(reasons.map(whyNothing)).size, reasons.length);
    assert.equal(whyNothing('closed'), whyNothing('file'));
    assert.equal(whyNothing('too_long'), whyNothing('unusable'));
    assert.equal(whyNothing(null), whyNothing('unusable'));
});
