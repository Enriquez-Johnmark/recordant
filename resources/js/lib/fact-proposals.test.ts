// W14.15 (D-263): what a Fact that AI proposes says, and what its form starts with.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { asksAtOnce, effectLine, type FactProposal, type FactSays, typedFrom, whyNoFacts } from './fact-proposals.ts';

const old: FactSays = { name: 'Monthly rent', kind: 'amount', value: '50000.00', currency: 'PHP', from: '2024-06-01', until: null };
const proposal: FactProposal = {
    id: 'p1', name: 'Monthly rent', kind: 'amount', value: '55000.00', currency: 'PHP', from: '2026-01-01', until: null, page: 3,
    about: { to: 'contact', id: 'c1', name: 'Ang Realty' }, effect: { does: 'follows', before: [old], last: '2025-12-31' },
};

test('what becomes of what it says already is said with its days', () => {
    assert.equal(effectLine(proposal.effect), 'Now: PHP 50,000.00 (From Jun 1, 2024). That ends on Dec 31, 2025.');
    assert.equal(effectLine({ does: 'differs', before: [{ ...old, from: null }, old] }), 'Now: PHP 50,000.00; PHP 50,000.00 (From Jun 1, 2024). You say what is right.');
    assert.equal(effectLine({ does: 'restates' }), 'Recorded already. This page becomes one more source.');
    assert.equal(effectLine({ does: 'new' }), null);
});

test('the form starts with what is proposed, for the one it is about', () => {
    assert.deepEqual(typedFrom(proposal, { to: 'project', id: 'j1' }), {
        to: 'contact', id: 'c1', name: 'Monthly rent', kind: 'amount', value: '55000.00', currency: 'PHP', unit: '',
        from: '2026-01-01', until: '', page: '3', earlier: 'changed', proposal: 'p1',
    });
    const other = typedFrom({ ...proposal, about: null, effect: { does: 'differs', before: [old] } }, { to: 'project', id: 'j1' });
    // What is right is then the person's to say.
    assert.deepEqual([other.to, other.id, other.earlier], ['project', 'j1', '']);
});

test('the form asks at once only when something is in the way', () => {
    assert.equal(asksAtOnce({ does: 'new' }), null);
    assert.equal(asksAtOnce({ does: 'restates' }), null);
    assert.equal(asksAtOnce(proposal.effect), 'It says already: PHP 50,000.00 (From Jun 1, 2024). Say what is right.');
});

test('why nothing came of it says what to do', () => {
    assert.match(whyNoFacts('limit'), /this month/);
    assert.match(whyNoFacts('no_reply'), /Try again later/);
    assert.match(whyNoFacts('something new'), /Record its Facts yourself/);
});
