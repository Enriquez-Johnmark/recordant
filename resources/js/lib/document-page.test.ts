// W2.13 (D-158): a Document's Activity log entries in plain sentences.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { type Arriving, arrived, changesOf, describe, type DocumentDetails, type DocumentEntry, editable, formValues, markingHint, valueText, versionName, type VersionRow, waitingDraft, whoName } from './document-page.ts';

const entry = (action: string, values: DocumentEntry['values'] = {}, more: Partial<DocumentEntry> = {}): DocumentEntry => ({
    id: 'E', at: '2026-12-22T01:00:00Z', by: { kind: 'member', name: 'Maria' }, action, number: 2, ip: null, device: null, values, ...more,
});
const said = (action: string, values?: DocumentEntry['values'], more?: Partial<DocumentEntry>) => {
    const { who, did } = describe(entry(action, values, more));
    return who === null ? did : `${who} ${did}`;
};

test('each entry is one plain sentence', () => {
    assert.equal(said('document.uploaded', { filename: 'lease.pdf' }), 'Maria uploaded lease.pdf');
    assert.equal(said('document.filed', { folder: 'Contracts', type: 'Contract', file_as: 'official' }), 'Maria filed it in Contracts as Contract, Official');
    assert.equal(said('document.moved', { from: 'Contracts', to: 'Finance' }), 'Maria moved it from Contracts to Finance');
    assert.equal(said('document.trashed'), 'Maria moved it to Trash');
    assert.equal(said('document.restored'), 'Maria took it out of Trash');
    assert.equal(said('version.added', { filename: 'rev B.pdf', size: 10 }), 'Maria added v2 from rev B.pdf');
    // Its name was blanked for a data-subject erasure.
    assert.equal(said('version.added'), 'Maria added v2');
    assert.equal(said('version.marked_official', { old: 'draft' }), 'Maria marked v2 Official');
    assert.equal(said('version.marked_official', { old: 'withdrawn' }), 'Maria restored v2 as Official');
    assert.equal(said('version.superseded', { by: 3 }), 'v2 became Superseded by v3');
    assert.equal(said('version.trashed'), 'Maria moved v2 to Trash');
    assert.equal(said('version.restored'), 'Maria took v2 out of Trash');
    assert.equal(said('document.downloaded'), 'Maria downloaded v2');
});

test('what the person may not know is left out, and nothing says so', () => {
    assert.equal(said('document.moved', { from: null, to: 'Finance' }), 'Maria moved it to Finance');
    assert.equal(said('document.moved', { from: null, to: null }), 'Maria moved it');
    assert.equal(said('document.filed', { folder: null, type: null, file_as: null }), 'Maria filed it');
    assert.equal(said('document.uploaded', { filename: null }), 'Maria uploaded the file');
    assert.equal(said('something.new'), 'Maria made a change');
});

test('who did it is a member, someone who left, or Recordant itself', () => {
    assert.deepEqual(
        [whoName({ kind: 'member', name: 'Ana' }), whoName({ kind: 'left' }), whoName({ kind: 'system' })],
        ['Ana', 'Someone who has left', 'Recordant'],
    );
});

test('a reason, a note and where a view came from follow the sentence', () => {
    assert.deepEqual(describe(entry('version.withdrawn', { reason: 'Wrong page', note: 'See Ana' })).notes, ['Reason: Wrong page', 'Note: See Ana']);
    assert.deepEqual(describe(entry('version.marked_official', { old: 'draft', note: null })).notes, []);
    assert.deepEqual(describe(entry('document.viewed', {}, { device: 'Chrome on Windows', ip: '203.0.113.7' })).notes, ['Chrome on Windows · 203.0.113.7']);
});

test('a change shows the old and new values, each in words', () => {
    const { did, changes } = describe(entry('document.details_changed', {
        old: { title: '2026-01-01', amount: null, sensitivity: 'internal', type_id: 'X', details: { F: '2026-03-01', G: true } },
        new: { title: 'Lease', amount: { amount: '1234.50', currency: 'PHP' }, sensitivity: 'sensitive_personal', type_id: 'Y', details: { F: null, G: false } },
        labels: { F: 'Due date', G: 'E-invoice' },
    }));
    assert.equal(did, 'changed the details');
    assert.deepEqual(changes, [
        { label: 'Title', from: '2026-01-01', to: 'Lease' },
        { label: 'Amount', from: null, to: 'PHP 1,234.50' },
        { label: 'Sensitivity label', from: 'Internal', to: 'Sensitive personal information' },
        { label: 'Due date', from: 'Mar 1, 2026', to: null },
        { label: 'E-invoice', from: 'Yes', to: 'No' },
    ]);
    assert.deepEqual(changesOf({ revision_label: null, issue_status: 'As-Built' }, { revision_label: 'Rev B', issue_status: 'As-Built' }), [
        { label: 'Revision label', from: null, to: 'Rev B' },
    ]);
    assert.deepEqual(changesOf({ paper_original: null }, { paper_original: 'kept' }), [{ label: 'Paper original', from: null, to: 'We keep it' }]);
    assert.deepEqual(changesOf(null, null), []);
});

test('a value and a Version are named in words', () => {
    assert.equal(valueText(false), 'No');
    assert.equal(valueText(''), null);
    assert.equal(valueText({ other: 1 }), null);
    assert.equal(versionName(3, { revision_label: 'Rev C', issue_status: null }), 'v3 · Rev C');
});

const version = (number: number, state: VersionRow['state'], mark = true): VersionRow => ({
    id: `V${number}`, number, state, labels: { revision_label: null, issue_status: null }, added_at: '2026-12-22T01:00:00Z', added_by: { kind: 'system' },
    based_on: null, reason: null, marked: null, signature: null, can: { mark, withdraw: false, label: true, trash: false },
});

test('the main button marks the newest Draft, when it is newer than the Official', () => {
    assert.equal(waitingDraft([version(3, 'draft'), version(2, 'draft'), version(1, 'official')])?.number, 3);
    assert.equal(waitingDraft([version(2, 'draft'), version(1, 'withdrawn')])?.number, 2);
    assert.equal(waitingDraft([version(3, 'official'), version(2, 'draft')]), null);
    assert.equal(waitingDraft([version(2, 'draft', false), version(1, 'official')]), null);
    assert.equal(waitingDraft([version(1, 'official')]), null);
});

const upload = (id: string, status: Arriving['status']): Arriving => ({ id, filename: `${id}.pdf`, status, reject_reason: null });

test('a file that was checked and is no longer on its way is a Version now', () => {
    const before = [upload('a', 'quarantined'), upload('b', 'quarantined'), upload('c', 'quarantined'), upload('d', 'rejected')];
    assert.deepEqual(arrived(before, [upload('b', 'rejected'), upload('c', 'quarantined')]), ['a.pdf']);
    assert.deepEqual(arrived([], [upload('a', 'quarantined')]), []);
});

test('marking says what becomes of the Official there is', () => {
    assert.equal(markingHint(3, null), 'People with View will see v3.');
    assert.equal(markingHint(3, 1), 'v1 becomes Superseded, and people with View will see v3 instead.');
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
