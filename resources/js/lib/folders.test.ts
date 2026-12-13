// W2.7 (D-151): the Folder tree as one person sees it.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { confidentiality, moveTargets, type SeenFolder, tree, within } from './folders.ts';

const folder = (id: string, parent: string | null, name: string, level: SeenFolder['level'] = 'manage'): SeenFolder => ({
    id,
    parent_id: parent,
    name,
    path: name,
    restricted: false,
    own_list: parent === null,
    confidential: false,
    marked_confidential: false,
    level,
    documents: 0,
});

const folders = [
    folder('G', null, 'General'),
    folder('C', null, 'contracts'),
    folder('L', 'C', 'Leases'),
    folder('A', 'C', 'Archive', 'view'),
    folder('P', 'C', 'Payroll'),
    folder('Y', 'P', '2026'),
];

test('each Folder is followed by those inside it, by name whatever the case', () => {
    assert.deepEqual(
        tree(folders).map((row) => [row.id, row.depth, row.children]),
        [
            ['C', 0, 3],
            ['A', 1, 0],
            ['L', 1, 0],
            ['P', 1, 1],
            ['Y', 2, 0],
            ['G', 0, 0],
        ],
    );
});

test('a Folder whose parent the person cannot see is drawn at the top', () => {
    const seen = [folder('Y', 'P', '2026'), folder('G', null, 'General')];
    assert.deepEqual(
        tree(seen).map((row) => [row.id, row.depth]),
        [
            ['Y', 0],
            ['G', 0],
        ],
    );
});

test('within finds a Folder and everything inside it', () => {
    assert.deepEqual([...within(folders, 'C')].toSorted(), ['A', 'C', 'L', 'P', 'Y']);
    assert.deepEqual([...within(folders, 'P')].toSorted(), ['P', 'Y']);
});

test('a Folder moves only into one the person manages, never into itself', () => {
    const payroll = folders.find((f) => f.id === 'P');
    assert.ok(payroll);
    assert.deepEqual(
        moveTargets(folders, payroll).map((target) => target.id),
        // Not Payroll or 2026 inside it, not Contracts where it is, not the
        // Archive the person only views.
        ['L', 'G'],
    );
});

// W2.8 (D-152): what the Confidential switch offers for each kind of Folder.
test('a Folder with its own list can be marked; one inside a marked Folder is Confidential already', () => {
    const top = folder('T', null, 'Personnel');
    assert.equal(confidentiality(top), 'can-mark');
    assert.equal(confidentiality({ ...top, confidential: true, marked_confidential: true }), 'marked');
    const inside = folder('I', 'T', 'Cases');
    assert.equal(confidentiality(inside), 'follows');
    assert.equal(confidentiality({ ...inside, confidential: true }), 'inside');
    // Restricted inside a marked Folder: its own list, Confidential from above.
    const sealed = { ...inside, restricted: true, own_list: true, confidential: true };
    assert.equal(confidentiality(sealed), 'inside');
    assert.equal(confidentiality({ ...sealed, marked_confidential: true }), 'marked');
});
