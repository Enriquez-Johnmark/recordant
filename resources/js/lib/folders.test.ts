// W2.7 (D-151): the Folder tree as one person sees it.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { confidentiality, folderUrl, membersLine, moveTargets, reasonLine, type SeenFolder, tree, waysLine, within } from './folders.ts';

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

// W2.9 (D-154): the words of the two access panels.
test('why someone can open a Folder names the Folder whose list gives it', () => {
    assert.equal(
        reasonLine({ via: 'role', role: 'Staff', level: 'contribute', list: 'Finance › Payables' }),
        'Finance › Payables gives the Staff role Contribute.',
    );
    assert.equal(reasonLine({ via: 'person', role: null, level: 'manage', list: 'Finance' }), 'Finance gives you Manage.');
    assert.equal(
        reasonLine({ via: 'admin', role: 'Owner', level: 'manage', list: null }),
        'Your role, Owner, manages every Folder that isn’t Confidential.',
    );
});

test('everyone who can open it says each way a person gets in', () => {
    assert.equal(
        waysLine([
            { via: 'person', role: null, level: 'manage' },
            { via: 'role', role: 'Staff', level: 'view' },
        ]),
        'On the list with Manage · Staff role: View',
    );
    assert.equal(waysLine([{ via: 'admin', role: 'Admin', level: 'manage' }]), 'Admin role: Manage');
    assert.deepEqual([0, 1, 12].map(membersLine), ['No one has this role yet', '1 member', '12 members']);
});

test('each tab of a Folder has its own address', () => {
    assert.equal(folderUrl('F', 'documents'), '/folders?folder=F');
    assert.equal(folderUrl('F', 'access'), '/folders?folder=F&tab=access');
});
