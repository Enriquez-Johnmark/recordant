import assert from 'node:assert/strict';
import { test } from 'node:test';
import { countedLine, countFrom, type DocumentRetention, missingLine, noneLine, retentionUrl, ruleLine, tooSoonLine, untilLine } from './retention.ts';

const rule = { years: 10, from: 'expiry_date', source: 'Our adviser' } as const;

test('a rule says how long and from which day, in the company’s own word', () => {
    assert.equal(ruleLine(rule, 'Matter'), '10 years from its expiry date');
    assert.equal(ruleLine({ ...rule, years: 1, from: 'project_closed' }, 'Matter'), '1 year from the day its Matter closed');
    assert.equal(countedLine({ rule, counted_from: '2021-01-05' }, 'Matter'), 'Kept 10 years from its expiry date, Jan 5, 2021.');
    assert.equal(countedLine({ rule, counted_from: null }, 'Matter'), 'Kept 10 years from its expiry date.');
    assert.deepEqual(countFrom('Case').map(({ label }) => label), ['Document date', 'Event date', 'Expiry date', 'The day its Case closed']);
});

test('a Document says until when it is kept, or why nobody can say', () => {
    const of = (more: Partial<DocumentRetention>): DocumentRetention => ({
        rule: { ...rule, counted_from: null, still_open: false }, longer: null, until: null, over: false, ...more,
    });
    assert.equal(untilLine(of({ until: '2031-01-05' }), 'Matter'), 'Kept until Jan 5, 2031.');
    assert.equal(untilLine(of({ until: '2021-01-05', over: true }), 'Matter'), 'Was to be kept until Jan 5, 2021. That day has passed.');
    assert.equal(untilLine(of({}), 'Matter'), 'Nobody can say until when. Its expiry date is not filled in.');
    assert.equal(untilLine(of({ rule: { ...rule, from: 'project_closed', counted_from: null, still_open: true } }), 'Matter'), 'Its Matter is still open, so the time has not started.');
    assert.equal(untilLine(of({ rule: null }), 'Matter'), 'Its type has no retention rule, so it is kept until someone deletes it.');
    assert.equal(missingLine('project_closed', 'Matter'), 'It is linked to no Matter, or to a closed one without an end date.');
});

test('Trash says what goes before its time', () => {
    assert.equal(tooSoonLine({ until: '2031-01-05' }, 'Matter'), 'Its retention is not over: it is to be kept until Jan 5, 2031.');
    assert.equal(tooSoonLine({ until: null }, 'Matter'), 'Its retention is not over: the day it counts from is not recorded, or its Matter is still open.');
});

test('the list’s address leaves out what is usual, and an empty one says why', () => {
    assert.equal(retentionUrl({ which: 'over' }), '/retention');
    assert.equal(retentionUrl({ which: 'over', page: 2 }), '/retention?page=2');
    assert.equal(retentionUrl({ which: 'no_day', page: 3 }), '/retention?which=no_day&page=3');
    assert.match(noneLine('over', false), /^No Document type has a retention rule yet/);
    assert.equal(noneLine('over', true), 'Nothing you manage is past its retention.');
    assert.equal(noneLine('no_day', true), 'Every Document you manage has the day its retention counts from.');
});
