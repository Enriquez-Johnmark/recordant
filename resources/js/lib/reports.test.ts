import assert from 'node:assert/strict';
import { test } from 'node:test';
import { reportQuery, TABS, there, untilThen, waited } from './reports.ts';

test('an address holds what is not usual', () => {
    assert.equal(reportQuery({ report: 'types' }), '');
    assert.equal(reportQuery({ report: 'expiring', when: '30', page: 1 }), '?report=expiring');
    assert.equal(reportQuery({ report: 'expiring', when: 'passed', page: 3 }), '?report=expiring&when=passed&page=3');
    // Only one report asks for a period.
    assert.equal(reportQuery({ report: 'missing', when: '90', page: 2 }), '?report=missing&page=2');
    assert.deepEqual(TABS.map(({ href }) => href), ['/reports', '/reports?report=expiring', '/reports?report=inbox', '/reports?report=missing']);
});

test('days read as a person says them', () => {
    assert.deepEqual([0, 1, 30, -1, -1200].map(untilThen), ['Today', 'In 1 day', 'In 30 days', '1 day ago', '1,200 days ago']);
    assert.deepEqual([0, 1, 8].map(waited), ['Since today', '1 day', '8 days']);
});

test('what is there is what is neither missing nor expired', () => {
    assert.equal(there({ to: 'contact', id: '1', name: 'Ang', checklist: 'Supplier', types: 5, missing: ['Permit'], expired: ['Contract', 'Plan'] }), '2 of 5 there');
});
