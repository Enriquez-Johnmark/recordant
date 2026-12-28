// W2.6 (D-157): what the filing panel puts in, and never over a person's choice.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { DocumentType } from '../types.ts';
import { placeForLabel, placeForType, SENSITIVITIES, sensitivityLabel } from './sensitivity.ts';

const type = (default_sensitivity: DocumentType['default_sensitivity']): DocumentType => ({
    id: 't', name: 'Contract', aliases: [], default_file_as: 'official', default_sensitivity, issue_statuses: [],
    usually_on_paper: false, usually_expires: false, remind_days: [30], preset_key: null, retired: false, needs_approval: false, fields: [],
});
const suggested = { confidential: 'contracts', internal: 'general' };
const nothing = { sensitivity: '', folder: '' } as const;
const none = { sensitivity: false, folder: false };

test('filing starts with the type’s label and the Folder that label suggests', () => {
    assert.deepEqual(placeForType(nothing, none, type('confidential'), suggested), { sensitivity: 'confidential', folder: 'contracts' });
});

test('both follow the next type, and go when there is none', () => {
    const now = { sensitivity: 'confidential', folder: 'contracts' } as const;
    assert.deepEqual(placeForType(now, none, type('internal'), suggested), { sensitivity: 'internal', folder: 'general' });
    assert.deepEqual(placeForType(now, none, type(null), suggested), nothing);
    assert.deepEqual(placeForType(now, none, null, suggested), nothing);
});

test('a label the person chose stays, even no label', () => {
    const chosen = { sensitivity: true, folder: false };
    const now = { sensitivity: 'internal', folder: 'general' } as const;
    assert.deepEqual(placeForType(now, chosen, type('confidential'), suggested), now);
    assert.deepEqual(placeForType(nothing, chosen, type('confidential'), suggested), nothing);
});

test('a Folder the person picked stays, whatever the label', () => {
    const now = { sensitivity: 'internal', folder: 'payroll' } as const;
    const chosen = { sensitivity: true, folder: true };
    assert.deepEqual(placeForLabel(now, chosen, 'confidential', suggested), { sensitivity: 'confidential', folder: 'payroll' });
});

test('a label that suggests no Folder leaves it open', () => {
    const now = { sensitivity: 'internal', folder: 'general' } as const;
    assert.deepEqual(placeForLabel(now, none, 'public', suggested), { sensitivity: 'public', folder: '' });
});

test('each label is named in words', () => {
    assert.deepEqual(SENSITIVITIES.map((s) => s.value), ['public', 'internal', 'confidential', 'sensitive_personal']);
    assert.equal(sensitivityLabel('sensitive_personal'), 'Sensitive personal information');
});
