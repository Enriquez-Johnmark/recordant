// W6.1 (D-163): Contacts in words, and the address of their list.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { type AlreadyThere, type Preview, problemLine, templateUrl, toImport, whyThere } from './contact-import.ts';
import { type Contact, contactForm, contactsUrl, countOf, kindLabel, rolesOf, tinLine } from './contacts.ts';

const problem = (row: number) => ({ row, column: 'TIN', message: '' });

test('the address holds what is asked for and nothing blank', () => {
    assert.equal(contactsUrl({}), '/contacts');
    assert.equal(contactsUrl({ q: ' ', kind: null, role: '' }), '/contacts');
    assert.equal(contactsUrl({ q: ' Peña & Co ', kind: 'person', role: 'client' }, 2), '/contacts?q=Pe%C3%B1a+%26+Co&kind=person&role=client&page=2');
});

test('a Contact in words', () => {
    assert.equal(kindLabel('agency'), 'Government agency');
    assert.deepEqual([[true, true], [true, false], [false, true], [false, false]].map(([client = false, supplier = false]) => rolesOf({ client, supplier })),
        ['Client and supplier', 'Client', 'Supplier', null]);
    assert.deepEqual([countOf(0), countOf(1), countOf(1200)], ['0 Contacts', '1 Contact', '1,200 Contacts']);
});

test('a TIN someone is not given is only said to be there', () => {
    assert.equal(tinLine({ tin: '12345678900000', tin_recorded: true }), '123-456-789-00000');
    assert.equal(tinLine({ tin: null, tin_recorded: true }), 'On record');
    assert.equal(tinLine({ tin: null, tin_recorded: false }), null);
});

test('the form starts with what the Contact holds', () => {
    const contact: Contact = {
        id: 'C', revision: 3, name: 'Ana', kind: 'person', client: true, supplier: false, tin: '12345678900000', tin_recorded: true, address: null, email: null, phone: '0917',
        people: [{ name: 'Bo', job: null, email: 'bo@example.test', phone: null }], added_at: '2026-12-22T01:00:00Z', added_by: { kind: 'left' }, imported: false,
    };
    assert.deepEqual(contactForm(contact), {
        revision: 3, name: 'Ana', kind: 'person', client: true, supplier: false, tin: '123-456-789-00000', address: '', email: '', phone: '0917',
        people: [{ key: 0, name: 'Bo', job: '', email: 'bo@example.test', phone: '' }], anyway: false,
    });
    // Its kind decides who is given the TIN, so nobody chooses it for them.
    assert.equal(contactForm(null).kind, '');
});

test('why a row is already there, and how many come in', () => {
    const none: AlreadyThere = { row: 5, name: 'Ana', tin_of: null, tin_row: null, name_of: null, name_row: null };
    assert.equal(whyThere({ ...none, name_of: 'ANA', tin_row: 2 }), 'A Contact is already named “ANA”. Row 2 has the same TIN.');
    assert.equal(whyThere({ ...none, name_row: 3, name_of: null, tin_of: 'Shop', tin_row: 2 }), 'Row 3 has the same name. “Shop” already has this TIN.');
    const preview: Preview = { rows: 1000, problems: [], already_there: [none], sample: [] };
    assert.deepEqual([toImport(preview, 'skip'), toImport(preview, 'add'), toImport(preview, '')], [999, 1000, 1000]);
});

test('rows with problems are counted once each', () => {
    const preview: Preview = { rows: 1000, problems: [problem(2), problem(2), problem(9)], already_there: [], sample: [] };
    assert.equal(problemLine(preview), '2 of 1,000 rows have something to put right');
    assert.equal(problemLine({ ...preview, rows: 1, problems: [problem(2)] }), '1 of 1 row has something to put right');
});

test('the template is the headings alone, marked as UTF-8 for Excel', () => {
    assert.equal(decodeURIComponent(templateUrl(['Name', 'Contact person'])), 'data:text/csv;charset=utf-8,\uFEFFName,Contact person\r\n');
});
