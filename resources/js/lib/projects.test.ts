// W6.2 (D-164): Projects in words, their list's address, and their form.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { choicesOf, chosenFrom, daysOf, endOnClosing, type FoundContact, type Project, projectForm, projectsUrl, statusLabel } from './projects.ts';

const days = (start: string | null, end: string | null) => daysOf({ starts_on: start, ends_on: end });
const contact = (id: string, name: string, kind: FoundContact['kind'] = 'person'): FoundContact => ({ id, name, kind });

const project: Project = {
    id: '01P', revision: 3, name: 'Annual audit', code: null, status: 'on_hold', starts_on: '2026-01-05', ends_on: null,
    contact_id: '01C', contact: 'Santos Hardware', contact_deleted: false,
    added_at: '2026-01-05T00:00:00Z', added_by: { kind: 'member', name: 'Jose' },
};

test('the address leaves out what is blank and what the list opens on', () => {
    assert.equal(projectsUrl({}), '/projects');
    assert.equal(projectsUrl({ q: ' ', status: 'open', contact: null }), '/projects');
    assert.equal(projectsUrl({ q: ' 2026-0 ', status: 'on_hold', contact: '01C' }, 2), '/projects?q=2026-0&status=on_hold&contact=01C&page=2');
});

test('a Project in words', () => {
    assert.equal(statusLabel('on_hold'), 'On hold');
    assert.equal(days('2026-01-05', '2026-04-30'), 'Jan 5, 2026 to Apr 30, 2026');
    assert.equal(days('2026-01-05', '2026-01-05'), 'Jan 5, 2026');
    assert.equal(days('2026-01-05', null), 'From Jan 5, 2026');
    assert.equal(days(null, '2026-04-30'), 'Until Apr 30, 2026');
    assert.equal(days(null, null), null);
});

test('the form starts with what the Project holds', () => {
    assert.deepEqual(projectForm(project), {
        revision: 3, name: 'Annual audit', code: '', contact: '01C', status: 'on_hold', starts_on: '2026-01-05', ends_on: '', anyway: false,
    });
    assert.equal(projectForm(null).status, 'active');
    assert.equal(projectForm(null).revision, null);
});

test('closing suggests today, and never replaces a date or ends before the start', () => {
    const today = '2026-12-22';
    const end = (starts_on: string, ends_on: string, status: 'active' | 'closed', suggested = false) => endOnClosing({ starts_on, ends_on }, status, today, suggested);
    assert.equal(end('', '', 'closed'), today);
    assert.equal(end(today, '', 'closed'), today);
    assert.equal(end('2026-12-23', '', 'closed'), '');
    assert.equal(end('', '2026-05-01', 'closed'), '2026-05-01');
    assert.equal(end('', '', 'active'), '');
    assert.equal(end('', '2026-05-01', 'active'), '2026-05-01');
    assert.equal(end('', today, 'active', true), '');
});

test('Contacts of one name are told apart, and one typed in full is chosen', () => {
    const choices = choicesOf([contact('1', 'Ana Reyes'), contact('2', 'Bo'), contact('3', 'BO', 'agency'), contact('4', 'Bo'), contact('5', 'Ana Reyes-Cruz')]);
    assert.deepEqual(choices.map(({ value }) => value), ['Ana Reyes', 'Bo (Person)', 'BO (Government agency)', 'Bo (Person, 2)', 'Ana Reyes-Cruz']);
    assert.equal(chosenFrom(choices, ' ana reyes ')?.id, '1');
    assert.equal(chosenFrom(choices, 'bo (person, 2)')?.id, '4');
    assert.equal(chosenFrom(choices, 'ana'), null);
    assert.equal(chosenFrom(choices, 'bo'), null);
});
