// W9.2 (D-166): how related Documents are grouped and named.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { aboutDocument, byRelation, type Relation, type RelatedDocument } from './related.ts';

const related = (id: string, relation: Relation): RelatedDocument => ({
    id, relation, can_remove: true, document: { id: `D${id}`, title: id, type_name: 'Contract', reference: null, document_date: null },
});

test('each relation there is has its Documents, in one order whatever comes first', () => {
    const groups = byRelation([related('1', 'replaced_by'), related('2', 'amended_by'), related('3', 'replaced_by')]);
    assert.deepEqual(groups.map(({ relation, documents }) => [relation, documents.map(({ id }) => id)]), [['amended_by', ['2']], ['replaced_by', ['1', '3']]]);
    assert.deepEqual(byRelation([]), []);
});

test('a Document is told apart by its type, date and reference, when it has them', () => {
    const { document } = related('1', 'amends');
    assert.equal(aboutDocument(document), 'Contract');
    assert.equal(aboutDocument({ ...document, document_date: '2026-03-01', reference: 'REF-1' }), 'Contract · Mar 1, 2026 · REF-1');
});
