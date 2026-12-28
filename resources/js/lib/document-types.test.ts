// W2.3 (D-153): the filing panel's type picker finds a type by name or alias.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { DocumentType } from '../types.ts';
import { aliasLabel, kindLabel, moved, resolveType, splitAliases, splitOptions, reminderLine, stepKind } from './document-types.ts';

const type = (id: string, name: string, aliases: string[] = []): DocumentType => ({
    id,
    name,
    aliases,
    default_file_as: 'official',
    default_sensitivity: null,
    issue_statuses: [],
    usually_on_paper: false,
    usually_expires: false, remind_days: [30],
    preset_key: null,
    retired: false,
    needs_approval: false,
    fields: [],
});

const receipt = type('3', 'Payment Receipt (OR / CR / AR)', ['Official Receipt', 'OR']);
const contract = type('2', 'Contract / Agreement');
const types = [type('1', 'BIR 2307', ['2307']), contract, receipt, type('4', 'OR')];

test('a name typed in any capitals finds its type', () => {
    assert.equal(resolveType(types, '  contract / agreement ')?.id, '2');
});

test('an alias finds its type', () => {
    assert.equal(resolveType(types, 'official receipt')?.id, '3');
    assert.equal(resolveType(types, '2307')?.id, '1');
});

test('a name wins over an alias', () => {
    assert.equal(resolveType(types, 'or')?.id, '4');
});

test('part of a name, or nothing, finds nothing', () => {
    assert.equal(resolveType(types, 'Contract'), null);
    assert.equal(resolveType(types, '   '), null);
});

test('the list shows a type\'s aliases', () => {
    assert.equal(aliasLabel(receipt), 'Also: Official Receipt, OR');
    assert.equal(aliasLabel(contract), '');
});

test('aliases are typed on one line, separated by commas', () => {
    assert.deepEqual(splitAliases(' OR, Official Receipt ,, '), ['OR', 'Official Receipt']);
    assert.deepEqual(splitAliases(''), []);
});

test('options are typed one per line', () => {
    assert.deepEqual(splitOptions('VATable\n  VAT-exempt \n\nZero-rated\n'), ['VATable', 'VAT-exempt', 'Zero-rated']);
});

test('a field moves one place up or down, and not past either end', () => {
    assert.deepEqual(moved(['a', 'b', 'c'], 1, -1), ['b', 'a', 'c']);
    assert.deepEqual(moved(['a', 'b', 'c'], 1, 1), ['a', 'c', 'b']);
    assert.deepEqual(moved(['a', 'b', 'c'], 0, -1), ['a', 'b', 'c']);
    assert.deepEqual(moved(['a', 'b', 'c'], 2, 1), ['a', 'b', 'c']);
});

test('each kind is named in words', () => {
    assert.equal(kindLabel('yes_no'), 'Yes or no');
    assert.equal(kindLabel('amount'), 'Amount');
});

test('a type says when it reminds', () => {
    assert.equal(reminderLine([30]), 'Reminds 30 days before a Document expires.');
    assert.equal(reminderLine([60, 30, 1]), 'Reminds 60, 30 and 1 days before a Document expires.');
    assert.equal(reminderLine([1]), 'Reminds 1 day before a Document expires.');
    assert.equal(reminderLine([30, 7, 0]), 'Reminds 30 and 7 days before and on the day a Document expires.');
    assert.equal(reminderLine([0]), 'Reminds on the day a Document expires.');
    assert.equal(reminderLine([]), null);
});

test('a step names a role or one person (W10.1)', () => {
    assert.equal(stepKind('role:01J'), 'Anyone with this role');
    assert.equal(stepKind('person:7'), 'This person');
});
