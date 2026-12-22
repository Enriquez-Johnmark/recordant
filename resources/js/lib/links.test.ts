// W6.3 (D-179): choosing Links, and what is said of them.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { byType, type DocumentLink, type LinkType, pointTo, projectChoices, recordUrl, typesFor, usedFor } from './links.ts';

const type = (id: string, for_contacts: boolean, for_projects: boolean, retired = false): LinkType => ({ id, name: id, for_contacts, for_projects, retired });
const TYPES = [type('both', true, true), type('witness', true, false), type('phase', false, true), type('old', true, true, true)];

const link = (id: string, link_type: string): DocumentLink => ({ id, link_type, to: 'contact', record_id: 'r', name: id, code: null, deleted_at: null });

test('only types for that kind and not retired are offered', () => {
    assert.deepEqual(typesFor(TYPES, 'contact').map(({ id }) => id), ['both', 'witness']);
    assert.deepEqual(typesFor(TYPES, 'project').map(({ id }) => id), ['both', 'phase']);
});

test('pointing to the other kind forgets who was chosen, and a type that is not for it', () => {
    const chosen = { to: 'contact', id: 'ang', link_type: 'both' } as const;
    assert.deepEqual(pointTo(chosen, 'project', TYPES), { to: 'project', id: '', link_type: 'both' });
    assert.deepEqual(pointTo({ ...chosen, link_type: 'witness' }, 'project', TYPES), { to: 'project', id: '', link_type: '' });
    assert.equal(pointTo(chosen, 'contact', TYPES), chosen);
});

test('links are grouped by type in the order they come', () => {
    const groups = byType([link('a', 'About'), link('b', 'Contract of'), link('c', 'About')]);
    assert.deepEqual(groups.map(({ type: name, links }) => [name, links.map(({ id }) => id)]), [['About', ['a', 'c']], ['Contract of', ['b']]]);
});

test('each kind has its own page', () => {
    assert.equal(recordUrl({ to: 'contact', record_id: '1' }), '/contacts/1');
    assert.equal(recordUrl({ to: 'project', record_id: '1' }), '/projects/1');
});

test('what a type is for is said in the company\'s own word', () => {
    assert.deepEqual(TYPES.slice(0, 3).map((one) => usedFor(one, 'Matters')), ['Contacts and Matters', 'Contacts', 'Matters']);
});

test('projects that read the same are told apart', () => {
    assert.deepEqual(
        projectChoices([{ id: '1', name: 'Unit 3B', code: 'P-1' }, { id: '2', name: 'Unit 3B', code: null }, { id: '3', name: 'unit 3b', code: null }]).map(({ value }) => value),
        ['Unit 3B (P-1)', 'Unit 3B', 'unit 3b (2)'],
    );
});
