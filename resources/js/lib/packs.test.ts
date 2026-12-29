import assert from 'node:assert/strict';
import { test } from 'node:test';
import { atFirst, type Chosen, type Draft, type Offer, type OfferedFolder, type OfferedType, changed, newInType, packState, sent, some, standingLine, tick, tickFolder, tickType, typed, typeLine } from './packs.ts';

const type = (key: string, more: Partial<OfferedType> = {}): OfferedType => ({ key, name: key, aliases: [], standing: 'new', called: null, fields: [], new_fields: [], facts: [], new_facts: [], keep: null, ...more });
const folder = (key: string, parent: string | null = null, standing: OfferedFolder['standing'] = 'new'): OfferedFolder => ({ key, name: key, parent, standing });
const offer = (more: Partial<Offer> = {}): Offer => ({ id: '1', name: 'Firms', about: 'For firms', on: false, news: false, number: 2, withdrawn: false, word: null, types: [], folders: [], ...more });
const rule = { years: 10, from: 'document_date', source: 'R.A. 1' } as const;

test('what is new is ticked at first, and a retention period never', () => {
    const chosen = atFirst(offer({
        on: true,
        news: true,
        word: { word: { one: 'Case', many: 'Cases' }, now: { one: 'Project', many: 'Projects' }, suggested: true },
        types: [type('letter', { keep: rule }), type('report', { standing: 'left_out' }), type('paper', { standing: 'there', new_fields: [{ label: 'Year', kind: 'number' }] }), type('memo', { standing: 'name_taken' })],
        folders: [folder('clients'), folder('letters', 'clients'), folder('old', null, 'left_out'), folder('older', 'old')],
    }));
    assert.deepEqual(chosen, { number: 2, word: true, types: ['letter'], fields: ['paper'], keep: [], folders: ['clients', 'letters'] });
});

test('new fields that were left out before are not ticked again, and nothing of a withdrawn pack is', () => {
    const paper = type('paper', { standing: 'there', new_fields: [{ label: 'Year', kind: 'number' }] });
    assert.deepEqual(atFirst(offer({ on: true, types: [paper] })).fields, []);
    const chosen = atFirst(offer({ on: true, withdrawn: true, types: [type('letter')], folders: [folder('clients')] }));
    assert.equal(some(chosen), false);
});

test('a Folder is ticked with the one it goes in, and cleared with it', () => {
    const folders = [folder('clients'), folder('letters', 'clients'), folder('papers', 'clients'), folder('there', null, 'there'), folder('inside', 'there')];
    assert.deepEqual(tickFolder(folders, [], 'letters', true), ['clients', 'letters']);
    assert.deepEqual(tickFolder(folders, [], 'inside', true), ['inside']);
    assert.deepEqual(tickFolder(folders, ['clients', 'letters', 'inside'], 'clients', false), ['inside']);
    assert.deepEqual(tickFolder(folders, ['clients', 'letters', 'papers'], 'letters', false), ['clients', 'papers']);
});

test('leaving a type out leaves its suggestion out', () => {
    const none: Chosen = { number: 1, word: false, types: [], fields: [], keep: [], folders: [] };
    const both = tick(tickType(none, 'letter', true), 'keep', 'letter', true);
    assert.deepEqual([both.types, both.keep], [['letter'], ['letter']]);
    assert.deepEqual(tickType(both, 'letter', false), none);
    assert.equal(some(none), false);
    assert.equal(some({ ...none, word: true }), true);
});

test('what a type that is there would get is said', () => {
    const year = { label: 'Year', kind: 'number' };
    assert.deepEqual(newInType(type('letter', { new_fields: [year] })), { label: 'Add its new field', note: 'Year' });
    assert.deepEqual(newInType(type('letter', { new_facts: ['Fee', 'Partner'] })), { label: 'Add its new usual Facts', note: 'Fee, Partner' });
    assert.deepEqual(newInType(type('letter', { new_fields: [year], new_facts: ['Fee'] })), { label: 'Add its new fields and usual Facts', note: 'Year, Fee' });
    const news = atFirst(offer({ on: true, news: true, types: [type('letter', { standing: 'there', new_facts: ['Fee'] })] }));
    assert.deepEqual(news.fields, ['letter']);
});

test('why something cannot be ticked', () => {
    assert.equal(standingLine(type('Letter', { standing: 'there', called: 'Engagement' }), 'Document type'), 'You have it, as “Engagement”.');
    assert.equal(standingLine(type('Letter', { standing: 'there', called: 'Letter' }), 'Document type'), 'You have it.');
    assert.equal(standingLine(folder('Clients', null, 'name_taken'), 'Folder'), 'You already have a Folder of this name, so this one is left out.');
    assert.equal(standingLine(folder('Clients', 'x', 'closed'), 'Folder'), 'It goes in a Folder that you do not manage.');
    assert.equal(standingLine(folder('Clients', null, 'left_out'), 'Folder'), null);
});

const draft: Draft = {
    name: 'Firms',
    about: 'For firms',
    word: { one: 'Case', many: 'Cases' },
    types: [{
        key: 'letter', name: 'Letter', aliases: ['EL', 'Engagement'], default_file_as: 'draft', default_sensitivity: null, issue_statuses: [], usually_on_paper: true, usually_expires: false, remind_days: [60, 30], keep: rule,
        fields: [{ key: 'period', kind: 'choice', label: 'Period', options: ['Monthly', 'Yearly'] }],
        facts: [{ key: 'fee', name: 'Fee', kind: 'number', unit: 'pesos', several: true }],
    }],
    folders: [{ key: 'clients', name: 'Clients', inside: [{ key: 'letters', name: 'Letters' }] }],
};

test('a draft goes to the form and back without a change', () => {
    const { types, ...rest } = sent(typed(draft));
    assert.deepEqual(rest, { name: 'Firms', about: 'For firms', one: 'Case', many: 'Cases', folders: draft.folders });
    assert.deepEqual(types, [{
        key: 'letter', name: 'Letter', aliases: ['EL', 'Engagement'], draft: true, sensitivity: null, issue_statuses: [], on_paper: true, expires: false, remind_days: ['60', '30'], keep_years: '10', keep_from: 'document_date', keep_source: 'R.A. 1',
        fields: [{ key: 'period', kind: 'choice', label: 'Period', options: ['Monthly', 'Yearly'] }],
        facts: draft.types[0]?.facts,
    }]);
});

test('a row is changed or removed by the id the page gave it', () => {
    const form = typed(draft);
    const [first] = form.types;
    assert.ok(first);
    assert.equal(typeLine(first), '1 field, 1 usual Fact, retention suggested');
    assert.equal(typeLine({ ...first, keep_years: ' ', fields: [], facts: [] }), '0 fields');
    assert.equal(changed(form.types, first.id, { name: 'Other' })[0]?.name, 'Other');
    assert.deepEqual(changed(form.types, first.id, null), []);
    assert.equal(changed(form.types, -1, { name: 'Other' })[0]?.name, 'Letter');
    const [field] = first.fields;
    assert.ok(field);
    assert.deepEqual(sent({ ...form, types: [{ ...first, fields: [{ ...field, kind: 'text' }] }] }).types[0]?.fields[0]?.options, []);
});

test('how a pack stands on the console', () => {
    const row = { id: '1', name: 'Firms', number: 3, published_at: null, withdrawn: false, changed: false };
    assert.deepEqual(packState({ ...row, number: null, changed: true }), { tone: 'neutral', label: 'Not published' });
    assert.deepEqual(packState({ ...row, withdrawn: true }), { tone: 'neutral', label: 'Not offered' });
    assert.deepEqual(packState({ ...row, changed: true }), { tone: 'warn', label: 'Version 3, with changes waiting' });
    assert.deepEqual(packState(row), { tone: 'ok', label: 'Version 3' });
});
