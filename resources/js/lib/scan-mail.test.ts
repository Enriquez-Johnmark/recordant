import assert from 'node:assert/strict';
import { test } from 'node:test';
import { becameLine, filesIn, heldWhy, type Mail, removedOn } from './scan-mail.ts';

const mail: Mail = { id: 'M', from: 'copier@reyes.ph', proven: true, files: 2, arrived_at: '2026-12-01T20:00:00Z', state: 'held', why: 'sender', to: null, to_id: null, decided_by: null };

test('why an email waits is said without blaming its sender', () => {
    assert.equal(heldWhy(mail), 'Nobody approved this sender.');
    assert.match(heldWhy({ ...mail, why: 'unproven' }), /nothing proves that/);
    assert.match(heldWhy({ ...mail, why: 'person' }), /can’t use the Inbox now/);
    assert.match(heldWhy({ ...mail, why: 'unproven', from: null }), /doesn’t say clearly/);
});

test('the day it goes is the Manila day, 30 days on', () => {
    // It arrived on 2 December in Manila.
    assert.match(removedOn(mail), /1 Jan|Jan 1/);
});

test('what became of each is said', () => {
    const lines = [
        [{ state: 'removed' }, 'Removed after 30 days'],
        [{ state: 'removed', decided_by: 'Maria' }, 'Removed by Maria'],
        [{ state: 'let_in', decided_by: 'Maria' }, 'Let in by Maria. Its files are on their way.'],
        [{ state: 'let_in' }, 'Let in. Its files are on their way.'],
        [{ state: 'taken', to: 'Jose' }, 'Sent to the Inbox of Jose'],
        [{ state: 'taken' }, 'Sent to an Inbox'],
        [{ state: 'taken', to: 'Jose', decided_by: 'Maria' }, 'Sent to the Inbox of Jose, let in by Maria'],
        [{ state: 'nothing', why: 'too_many' }, 'Not taken: an email can bring up to 50 files.'],
        [{ state: 'nothing', why: 'gone' }, 'Not taken: the email was no longer there. Send it again.'],
        [{ state: 'nothing', why: 'no_file' }, 'Nothing to take: it had no file.'],
    ] as [Partial<Mail>, string][];
    for (const [change, line] of lines) assert.equal(becameLine({ ...mail, ...change }), line);
    assert.deepEqual([0, 1, 2].map(filesIn), ['No file', '1 file', '2 files']);
});
