import assert from 'node:assert/strict';
import { test } from 'node:test';
import { asksFor, filledWith, forRecord, onlyType, written } from './templates.ts';

const type = (id: string, for_contacts: boolean, for_projects: boolean) => ({ id, name: id, for_contacts, for_projects, retired: false });

test('every place says what it is filled with, in the company’s word', () => {
    assert.equal(filledWith('contact.tin', 'Matter'), 'The TIN, with its dashes');
    assert.equal(filledWith('matter.name', 'Matter'), 'The Matter’s name');
    assert.equal(filledWith('matter.code', 'Matter'), 'The Matter’s code');
    assert.equal(written('today'), '{{today}}');
});

test('what a template asks for is said', () => {
    assert.equal(asksFor({ asks_contact: true, asks_project: false }, 'Matter'), 'Asks for one Contact');
    assert.equal(asksFor({ asks_contact: false, asks_project: true }, 'Matter'), 'Asks for one Matter');
    assert.equal(asksFor({ asks_contact: true, asks_project: true }, 'Case'), 'Asks for one Contact and one Case');
});

test('the Contact or Project someone came from goes along', () => {
    assert.equal(forRecord('/templates', { contact: 'A', project: null }), '/templates?contact=A');
    assert.equal(forRecord('/templates', { contact: null, project: 'B' }), '/templates?project=B');
    assert.equal(forRecord('/templates', { contact: null, project: null }), '/templates');
});

test('the only Link type for a Contact is chosen already', () => {
    assert.equal(onlyType([type('a', true, false), type('b', false, true)], 'contact'), 'a');
    assert.equal(onlyType([type('a', true, false), type('b', true, true)], 'contact'), '');
    assert.equal(onlyType([], 'contact'), '');
});
