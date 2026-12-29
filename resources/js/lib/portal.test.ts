// W12.2 (D-250): what the client portal says.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { formatDate } from './format.ts';
import { askedBy, askedFor, documentLine, type OutsidePerson, personLine, type ToAnswer } from './portal.ts';

const permit: ToAnswer = { id: 'R1', type_name: 'Permit', needed: 'The 2027 one', by: 'Ana Reyes', due_on: '2027-01-15', overdue: false };

test('what is asked for is said once, in the words of whoever asks', () => {
    assert.equal(askedFor(permit), 'The 2027 one');
    assert.equal(askedBy(permit), 'Permit · Asked by Ana Reyes · Needed by Jan 15, 2027');
    assert.equal(askedFor({ ...permit, needed: null }), 'Permit');
    assert.equal(askedBy({ ...permit, needed: null, due_on: null }), 'Asked by Ana Reyes');
    assert.equal(askedFor({ ...permit, needed: null, type_name: null }), 'A document');
    assert.equal(askedBy({ ...permit, type_name: null, by: null, due_on: null }), '');
});

test('of a Document its type and date are said, when it has them', () => {
    const lease = { id: 'D', title: 'Lease', type_name: 'Contract', document_date: '2026-12-03' };
    assert.equal(documentLine(lease), 'Contract · Dec 3, 2026');
    assert.equal(documentLine({ ...lease, document_date: null }), 'Contract');
    assert.equal(documentLine({ ...lease, type_name: null, document_date: null }), '');
});

test('an admin reads when each was invited, came in and left', () => {
    const nina: OutsidePerson = { id: 'P', name: 'Nina', email: 'nina@client.test', state: 'invited', invited_at: '2026-12-01T01:00:00Z', expires_at: '2026-12-08T01:00:00Z', joined_at: null, ended_at: null, folders: [] };
    const [sent, until, joined, ended] = ['2026-12-01', '2026-12-08', '2026-12-02', '2026-12-20'].map((day) => formatDate(`${day}T01:00:00Z`));
    assert.equal(personLine(nina), `Sent ${sent} · Works until ${until}`);
    assert.equal(personLine({ ...nina, state: 'expired' }), `Sent ${sent} · Expired ${until}`);
    const inside = { ...nina, state: 'active', joined_at: '2026-12-02T01:00:00Z' } as const;
    assert.equal(personLine(inside), `Joined ${joined}`);
    assert.equal(personLine({ ...inside, state: 'ended', ended_at: '2026-12-20T01:00:00Z' }), `Ended ${ended}`);
});
