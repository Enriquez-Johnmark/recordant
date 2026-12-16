// W2.3 (D-153): the filing panel's type picker finds a type by name or alias.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { DocumentType } from '../types.ts';
import { aliasLabel, resolveType } from './document-types.ts';

const type = (id: string, name: string, aliases: string[] = []): DocumentType => ({
    id,
    name,
    aliases,
    default_file_as: 'official',
    preset_key: null,
    retired: false,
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
