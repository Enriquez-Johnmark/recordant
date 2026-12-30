// W2.13 (D-158): what the Document page says and offers.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { type Approval, approvalLine, approvalSteps, type Arriving, arrived, basedOn, type DocumentDetails, editable, formValues, hardToRead, markingHint, partlySearchable, valueText, versionName, type VersionRow, waitingDraft, whoName } from './document-page.ts';

test('who did it is a member, someone who left, or Recordant itself', () => {
    assert.deepEqual(
        [whoName({ kind: 'member', name: 'Ana' }), whoName({ kind: 'outside', name: 'Nina' }), whoName({ kind: 'left' }), whoName({ kind: 'system' })],
        ['Ana', 'Nina (outside the company)', 'Someone who has left', 'Recordant'],
    );
});

test('a value and a Version are named in words', () => {
    assert.equal(valueText(false), 'No');
    assert.equal(valueText('2026-03-01'), 'Mar 1, 2026');
    assert.equal(valueText({ amount: '1234.50', currency: 'PHP' }), 'PHP 1,234.50');
    assert.equal(valueText(''), null);
    assert.equal(valueText({ other: 1 }), null);
    assert.equal(versionName(3, { revision_label: 'Rev C', issue_status: null }), 'v3 · Rev C');
});

const version = (number: number, state: VersionRow['state'], mark = true): VersionRow => ({
    id: `V${number}`, number, state, labels: { revision_label: null, issue_status: null }, added_at: '2026-12-22T01:00:00Z', added_by: { kind: 'system' },
    capture: null, of_scan: null, based_on: null, out_of_date: false, same_as: null, reason: null, marked: null, signature: null, unapproved: false, approval: null, file: { name: 'Lease.pdf', size: 10, media_type: 'application/pdf', unchecked: null, virus: null, checked: null, first_pages: null, hard_pages: [], no_words: false, copy: null, preview: null, unlock: null }, can: { mark, mark_unapproved: false, ask: false, cancel: false, approve: false, withdraw: false, label: true, trash: false, read_again: false, evidence: false },
});

test('the main button marks the newest Draft, when it is newer than the Official', () => {
    assert.equal(waitingDraft([version(3, 'draft'), version(2, 'draft'), version(1, 'official')])?.number, 3);
    assert.equal(waitingDraft([version(2, 'draft'), version(1, 'withdrawn')])?.number, 2);
    assert.equal(waitingDraft([version(3, 'official'), version(2, 'draft')]), null);
    assert.equal(waitingDraft([version(2, 'draft', false), version(1, 'official')]), null);
    assert.equal(waitingDraft([version(1, 'official')]), null);
    const lacking = version(2, 'draft');
    assert.equal(waitingDraft([{ ...lacking, can: { ...lacking.can, mark_unapproved: true } }, version(1, 'official')]), null, 'not one that lacks approval');
});

const upload = (id: string, status: Arriving['status']): Arriving => ({ id, filename: `${id}.pdf`, status, reject_reason: null, slow: false });

test('a file that was checked and is no longer on its way is a Version now', () => {
    const before = [upload('a', 'quarantined'), upload('b', 'quarantined'), upload('c', 'quarantined'), upload('d', 'rejected')];
    assert.deepEqual(arrived(before, [upload('b', 'rejected'), upload('c', 'quarantined')]), ['a.pdf']);
    assert.deepEqual(arrived([], [upload('a', 'quarantined')]), []);
});

test('marking says what becomes of the Official there is', () => {
    const third = { number: 3, based_on: 1, out_of_date: false };
    assert.equal(markingHint(third, null), 'People with View will see v3.');
    assert.equal(markingHint(third, 1), 'v1 becomes Superseded, and people with View will see v3 instead.');
});

test('a Draft says when another Version became Official meanwhile (W9.2)', () => {
    assert.equal(basedOn({ based_on: 1, out_of_date: false }, 1), 'Based on v1');
    assert.equal(basedOn({ based_on: null, out_of_date: false }, null), null);
    assert.equal(basedOn({ based_on: 1, out_of_date: true }, 2), 'Based on v1, but v2 is now Official');
    assert.equal(basedOn({ based_on: 1, out_of_date: true }, null), 'Based on v1, which is no longer Official');
    assert.equal(basedOn({ based_on: null, out_of_date: true }, 2), 'Added before v2 became Official');
    // And where it is marked Official, which it may be all the same.
    assert.equal(
        markingHint({ number: 3, based_on: 1, out_of_date: true }, 2),
        'v2 becomes Superseded, and people with View will see v3 instead. Based on v1, but v2 is now Official, so check first that v3 has everything v2 changed.',
    );
    assert.equal(markingHint({ number: 3, based_on: 1, out_of_date: true }, null), 'People with View will see v3.');
});

const field = (id: string, kind: DocumentDetails['fields'][number]['kind'], value: DocumentDetails['fields'][number]['value'], options: string[] = []) => ({ id, label: id, kind, options, retired: false, preset_key: null, value });

test('the edit form starts with the values the Document has', () => {
    const fields = [
        field('A', 'text', 'ABC Realty'), field('B', 'yes_no', false), field('C', 'amount', { amount: '12.50', currency: 'USD' }),
        field('D', 'choice', 'Lease', ['Sale']), field('E', 'choice', 'Sale', ['Sale']), field('F', 'date', null),
    ];
    assert.deepEqual(formValues(fields), { details: { A: 'ABC Realty', B: 'no', C: '12.50', D: 'Lease', E: 'Sale' }, currencies: { C: 'USD' } });
    // A choice no longer offered may stay, so it is still on the list.
    assert.deepEqual(editable(fields).map((f) => f.options), [[], [], [], ['Sale', 'Lease'], ['Sale'], []]);
});

test('a file longer than we read says how much of it can be searched', () => {
    assert.equal(partlySearchable(2000), 'Search finds words on its first 2,000 pages only.');
});

const line = (hard_pages: number[], no_words = false) => hardToRead({ hard_pages, no_words });

test('a file whose words were hard to read says where', () => {
    assert.equal(line([]), null);
    assert.equal(line([1200]), 'Search misses words on page 1,200.');
    assert.equal(line([2, 5]), 'Search misses words on pages 2 and 5.');
    assert.equal(line([2, 5, 7, 8, 9]), 'Search misses words on pages 2, 5, 7, 8 and 9.');
    assert.equal(line([2, 5, 7, 8, 9, 11]), 'Search misses words on 6 of its pages, the first of them page 2.');
    assert.match(line([], true) ?? '', /^We found no words in this file/);
});

test('an approval says how it stands and who comes next (W10.1)', () => {
    const jose = { kind: 'member', name: 'Jose' } as const;
    const maria = { kind: 'member', name: 'Maria' } as const;
    const open: Approval = {
        state: 'open', asked_by: jose, asked_at: '2026-12-22T01:00:00Z', ended_by: null, ended_at: null, reason: null, stuck: false,
        steps: [{ name: 'Finance', by: maria, at: '2026-12-23T01:00:00Z' }, { name: 'Pia Santos', by: null, at: null }, { name: null, by: null, at: null }],
    };
    assert.equal(approvalLine(open), 'Waiting for approval, asked for by Jose, Dec 22, 2026');
    assert.deepEqual(approvalSteps(open), ['Finance: approved by Maria, Dec 23, 2026', 'Pia Santos: their turn', 'A role that was deleted: after that']);
    const ended = { ...open, ended_by: maria, ended_at: '2026-12-24T01:00:00Z' };
    assert.equal(approvalLine({ ...ended, state: 'approved' }), 'Approved, Dec 24, 2026');
    assert.equal(approvalLine({ ...ended, state: 'rejected' }), 'Not approved: rejected by Maria, Dec 24, 2026');
    assert.deepEqual(approvalSteps({ ...ended, state: 'rejected' }).slice(1), ['Pia Santos: rejected by Maria', 'A role that was deleted: did not decide']);
    assert.equal(approvalLine({ ...ended, state: 'cancelled' }), null);
});
