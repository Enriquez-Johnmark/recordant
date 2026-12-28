import assert from 'node:assert/strict';
import { test } from 'node:test';
import { type SupportRequest, wanted, whatBecame, whatItOpens } from './support-access.ts';

const asked: SupportRequest = {
    id: '1', company_id: 'a', company: '', emergency: false, staff: 'Ana', ticket: 'T-1', reason: 'Why', hours: 4,
    wants_downloads: false, downloads: false, state: 'waiting', asked_at: '2026-12-28T01:00:00Z', ends_at: null,
    ended_at: null, decided_by: null, own: false, folders: [],
};
const open: SupportRequest = { ...asked, state: 'open', decided_by: 'Maria', ends_at: '2026-12-28T05:00:00Z', folders: ['Contracts', 'Payroll / 2026'] };

test('a request says what was asked for', () => {
    assert.match(wanted(asked), /^Asked on Dec 28, .*, for 4 hours\.$/);
    assert.match(wanted({ ...asked, hours: 1, wants_downloads: true }), /, for 1 hour, and to download files\.$/);
});

test('it says who let our staff in, and until when', () => {
    assert.equal(whatBecame(asked), null);
    assert.match(whatBecame(open) ?? '', /^Let in by Maria, until Dec 28, /);
    assert.match(whatBecame({ ...open, state: 'over' }) ?? '', /^Let in by Maria\. It was over on /);
    assert.match(whatBecame({ ...open, state: 'ended', ended_at: '2026-12-28T02:00:00Z' }) ?? '', /^Let in by Maria\. Ended on /);
    assert.equal(whatBecame({ ...asked, state: 'refused', decided_by: 'Maria' }), 'Refused by Maria. Nobody was let in.');
    assert.match(whatBecame({ ...asked, state: 'unanswered' }) ?? '', /within 12 hours/);
    assert.match(whatBecame({ ...asked, state: 'withdrawn' }) ?? '', /^Withdrawn/);
});

test('an emergency says that no admin was asked', () => {
    const emergency = { ...open, emergency: true, decided_by: 'Ben' };
    assert.match(whatBecame(emergency) ?? '', /^Let in by Ben of our staff, without an admin, until /);
    assert.equal(whatItOpens(emergency), 'Every Folder that isn’t Confidential.');
});

test('what it opens is there once someone was let in', () => {
    assert.equal(whatItOpens(asked), null);
    assert.equal(whatItOpens(open), 'Contracts, Payroll / 2026.');
    assert.equal(whatItOpens({ ...open, folders: [], downloads: true }), 'No Folder that you can open. Files could be downloaded.');
});
