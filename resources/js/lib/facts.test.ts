// W14.12 (D-222): how a Fact reads, and what its form starts with.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { asUsual, closedLine, type Fact, factsUrl, newFact, notRecorded, onlyLink, pageLine, periodLine, typedOf, usualLine, valueLine } from './facts.ts';
import type { DocumentLink } from './links.ts';

const link = (record_id: string, more: Partial<DocumentLink> = {}): DocumentLink => ({ id: `l${record_id}`, link_type: 'About', to: 'contact', record_id, name: record_id, code: null, deleted_at: null, ...more });

test('each kind of value reads as what it is', () => {
    assert.equal(valueLine({ kind: 'amount', value: '55000.00', currency: 'PHP' }), 'PHP 55,000.00');
    assert.equal(valueLine({ kind: 'date', value: '2027-05-31' }), 'May 31, 2027');
    assert.equal(valueLine({ kind: 'text', value: '2027-05-31' }), '2027-05-31');
    assert.equal(valueLine({ kind: 'number', value: '1250.5', unit: 'sq m' }), '1,250.5 sq m');
    assert.equal(valueLine({ kind: 'number', value: '-12345678901234567890', unit: null }), '-12,345,678,901,234,567,890');
    assert.equal(valueLine({ kind: 'number', value: '0.123456' }), '0.123456');
});

test('the days are said as far as they are known', () => {
    assert.equal(periodLine({ from: '2024-06-01', until: '2025-05-31' }), 'Jun 1, 2024 to May 31, 2025');
    assert.equal(periodLine({ from: '2024-06-01', until: null }), 'From Jun 1, 2024');
    assert.equal(periodLine({ from: null, until: '2025-05-31' }), 'Until May 31, 2025');
    assert.equal(periodLine({ from: '2024-06-01', until: '2024-06-01' }), 'On Jun 1, 2024');
    assert.equal(periodLine({ from: null, until: null }), null);
});

test('what is held no more says why, on the day in Manila', () => {
    assert.equal(closedLine({ closed_as: 'corrected', held_until: '2026-03-09T16:30:00Z' }), 'Corrected on Mar 10, 2026');
    assert.equal(closedLine({ closed_as: null, held_until: null }), null);
});

test('a new one is about what the Document is linked to, when that is one thing', () => {
    assert.equal(onlyLink([]), null);
    assert.equal(onlyLink([link('a'), link('b')]), null);
    assert.deepEqual(onlyLink([link('a'), link('a', { link_type: 'Signed by' }), link('b', { deleted_at: '2026-01-01T00:00:00Z' })]), { to: 'contact', id: 'a', name: 'a' });
    assert.equal(newFact(null).id, '');
    assert.deepEqual([newFact({ to: 'project', id: 'p' }).to, newFact({ to: 'project', id: 'p' }).id], ['project', 'p']);
});

test('correcting one starts from what it says, on this Document’s page', () => {
    const fact = {
        id: 'f', about: { to: 'project', id: 'p', name: 'Lot 12', deleted: false }, name: 'Area', kind: 'number', value: '120', unit: null, from: null, until: '2025-01-01',
        sources: [{ document: 'other', page: 9 }, { document: 'd', page: 3 }],
    } as unknown as Fact;
    assert.deepEqual(typedOf(fact, 'd'), {
        to: 'project', id: 'p', name: 'Area', kind: 'number', value: '120', currency: 'PHP', unit: '', from: '', until: '2025-01-01', page: '3', earlier: '',
    });
});

test('each has its page and its address', () => {
    assert.equal(pageLine({ page: 3, number: 2 }), 'Page 3 of v2');
    assert.equal(factsUrl({ to: 'contact', id: '1' }), '/contacts/1/facts');
    assert.equal(factsUrl({ to: 'project', id: '1' }), '/projects/1/facts');
});

test('what the type usually says is offered until it is recorded', () => {
    const rent = { name: 'Monthly rent', kind: 'amount', unit: null, several: false } as const;
    const area = { name: 'Area', kind: 'number', unit: 'sq m', several: true } as const;
    const usual = [rent, area];
    const recorded = { name: 'MONTHLY rent' } as Fact;
    assert.deepEqual(notRecorded({ usual, facts: [recorded] }), [area]);
    assert.deepEqual(notRecorded({ usual, facts: [] }), usual);
    assert.deepEqual(asUsual(rent), { name: 'Monthly rent', kind: 'amount', unit: '', value: '' });
    assert.equal(asUsual(area).unit, 'sq m');
    assert.equal(usualLine(rent), 'Amount');
    assert.equal(usualLine(area), 'Number, in sq m · several at once');
});
