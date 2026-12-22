// The Documents on a Contact's or a Project's page (W6.4, D-180).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { type Attach, byYear, documentsUrl, firstPlace, placeProblems, type RecordDocument, withType } from './record-documents.ts';

const on = (id: string, day: string) => ({ id, day }) as RecordDocument;

test('Documents go under their year, in the order they come', () => {
    const listed = [on('a', '2026-03-01'), on('b', '2026-01-31'), on('c', '2024-12-31')];
    assert.deepEqual(byYear(listed).map(({ year, documents }) => [year, documents.map(({ id }) => id)]), [['2026', ['a', 'b']], ['2024', ['c']]]);
    assert.deepEqual(byYear([]), []);
});

test('the address keeps the type and page, and leaves out what is not asked', () => {
    assert.equal(documentsUrl('/contacts/c1', { type: null }), '/contacts/c1');
    assert.equal(documentsUrl('/contacts/c1', { type: null, page: 1 }), '/contacts/c1');
    assert.equal(documentsUrl('/projects/p1', { type: 't1', page: 2 }), '/projects/p1?type=t1&documents=2');
});

const attach: Attach = {
    document_types: [{ id: 'permit', name: 'Permit', folder: 'permits', file_as: 'official' }, { id: 'letter', name: 'Letter', folder: null, file_as: 'official' }],
    folders: [{ id: 'general', path: 'General' }, { id: 'permits', path: 'Permits' }],
    link_types: [{ id: 'about', name: 'About' }],
};

test('the form starts with whatever there is only one of', () => {
    assert.deepEqual(firstPlace(attach), { document_type: '', link_type: 'about', folder: '' });
    assert.deepEqual(firstPlace({ ...attach, folders: [{ id: 'general', path: 'General' }], link_types: [] }), { document_type: '', link_type: '', folder: 'general' });
});

test('a type brings its Folder, and one without leaves the Folder as it is', () => {
    const start = { document_type: '', link_type: 'about', folder: 'general' };
    assert.deepEqual(withType(start, 'permit', attach), { document_type: 'permit', link_type: 'about', folder: 'permits' });
    assert.deepEqual(withType(start, 'letter', attach), { document_type: 'letter', link_type: 'about', folder: 'general' });
});

test('what is missing is said for each field', () => {
    assert.deepEqual(Object.keys(placeProblems(null, { document_type: '', link_type: '', folder: '' })), ['file', 'document_type', 'link_type', 'folder']);
    assert.deepEqual(placeProblems(new File(['x'], 'x.pdf'), { document_type: 'a', link_type: 'b', folder: 'c' }), {});
    assert.deepEqual(Object.keys(placeProblems(new File(['x'], 'x.pdf'), { document_type: 'a', link_type: 'b', folder: '' })), ['folder']);
});
