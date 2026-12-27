import assert from 'node:assert/strict';
import { test } from 'node:test';
import { share, triggerLabel, verdict } from './search-watch.ts';

test('a share never hides the one there is', () => {
    assert.equal(share(0, 0), '–');
    assert.equal(share(0, 12), '0%');
    assert.equal(share(1, 1000), 'under 1%');
    assert.equal(share(3, 40), '8%');
    assert.equal(share(999, 1000), 'over 99%');
    assert.equal(share(7, 7), '100%');
});

test('one limit passed is enough to decide', () => {
    assert.match(verdict({ slow: 'does_not', nothing: 'too_early', text: 'holds' }), /limit has been passed: decide/);
    assert.match(verdict({ slow: 'holds', nothing: 'does_not', text: 'does_not' }), /decide/);
    assert.match(verdict({ slow: 'does_not', nothing: 'too_early', text: 'does_not' }), /Too few/);
    assert.match(verdict({ slow: 'does_not', nothing: 'does_not', text: 'too_early' }), /no limit/);
});

test('each trigger is said in words, and only one passed is a warning', () => {
    assert.deepEqual((['holds', 'does_not', 'too_early'] as const).map((one) => triggerLabel(one).tone), ['warn', 'ok', 'neutral']);
    assert.equal(triggerLabel('too_early').text, 'Too early');
});
