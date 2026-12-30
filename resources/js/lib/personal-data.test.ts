import assert from 'node:assert/strict';
import { test } from 'node:test';
import { erasable, type Found, foundLine, type FoundEntry, moreLine, reportRefusal } from './personal-data.ts';

const nothing: Found = { documents: [], trash: [], contacts: [], projects: [], folders: [], members: [], facts: [], comments: [], requests: [], holds: [], kept_longer: [], share_links: [], upload_links: [], mail_senders: [], outside: [], entries: [], more_documents: false, more_facts: false, more_comments: false, more_entries: false };
const some = (length: number) => Array.from({ length }, () => ({}));
const matters = { one: 'Matter', many: 'Matters' };
const entry = (id: string, can: boolean) => ({ id, erasable: can }) as FoundEntry;

test('what was found is said in one line, in the company’s own words', () => {
    assert.equal(foundLine(nothing, matters), 'Nothing you can open names this person.');
    assert.equal(foundLine({ ...nothing, entries: [entry('a', true)] }, matters), 'Found 1 log entry.');
    const found = { ...nothing, contacts: some(2), projects: some(1), facts: some(1), entries: some(1200) } as unknown as Found;
    assert.equal(foundLine(found, matters), 'Found 2 Contacts, 1 Matter, 1 Fact and 1,200 log entries.');
    assert.equal(foundLine({ ...nothing, outside: [{ id: 'P', name: 'Nina', email: 'nina@client.test' }] }, matters), 'Found 1 person outside the company.');
});

test('a list that was cut off says so', () => {
    assert.equal(moreLine(nothing, 2000), null);
    assert.match(moreLine({ ...nothing, more_entries: true }, 2000) ?? '', /more than 2,000 log entries,/);
    assert.match(moreLine({ ...nothing, more_documents: true, more_entries: true }, 2000) ?? '', /Documents and log entries,/);
    assert.match(moreLine({ ...nothing, more_documents: true, more_facts: true, more_entries: true }, 2000) ?? '', /2,000 Documents, Facts and log entries,/);
});

test('only what can be erased is chosen, and no more than fits at once', () => {
    const entries = [entry('a', true), entry('b', false), entry('c', true), entry('d', true)];
    assert.deepEqual(erasable(entries, 10), ['a', 'c', 'd']);
    assert.deepEqual(erasable(entries, 2), ['a', 'c']);
});

test('a report that could not be made says why', () => {
    assert.equal(reportRefusal(422, null, { names: 'Type the person’s name.' }), 'Type the person’s name.');
    assert.match(reportRefusal(403, null, {}), /role/);
    assert.match(reportRefusal(429, null, {}), /minute/);
    assert.equal(reportRefusal(503, { message: 'Not logged.' }, {}), 'Not logged.');
    assert.match(reportRefusal(500, { message: 'secret' }, {}), /could not be made/);
});
