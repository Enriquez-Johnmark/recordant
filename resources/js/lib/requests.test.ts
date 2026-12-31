// W10.3 (D-231): what requests and checklists say.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { formatTime } from './format.ts';
import { answered, approveLine, askedLine, attachUrl, endedLine, type MyRequest, myLine, type OpenRequest, progress, type Required, wanted } from './requests.ts';

const pia = { kind: 'member', name: 'Pia Lim' } as const;
const jose = { kind: 'member', name: 'Jose Reyes' } as const;
const open: OpenRequest = { id: 'R1', type_id: 'T', type_name: 'Permit', needed: 'The 2027 one', of: pia, by: jose, due_on: '2027-03-11', overdue: false, can_cancel: true };
const mine: MyRequest = { id: 'R1', to: 'project', record: 'P1', name: 'Makati', type_name: 'Permit', needed: null, of: pia, by: jose, asked_at: '2027-03-01T01:00:00Z', ended_at: null, ended_by: null, due_on: '2027-03-11', overdue: false, state: 'open', document: null };

const type = (standing: Required['standing']): Required => ({ id: standing, name: standing, retired: false, standing });

test('a request says what is asked, of whom and by when', () => {
    assert.equal(wanted(open), 'Permit · The 2027 one');
    assert.equal(wanted(mine), 'Permit');
    assert.equal(wanted({ needed: null, type_name: null }), 'A Document');
    assert.equal(wanted({ needed: 'The 2027 one', type_name: null }), 'The 2027 one');
    assert.equal(askedLine(open), 'Asked of Pia Lim by Jose Reyes · Needed by Mar 11, 2027');
    assert.equal(askedLine({ ...open, needed: null, due_on: null, by: { kind: 'left' } }), 'Asked of Pia Lim by Someone who has left');
});

test('each of its two people reads of the other', () => {
    assert.equal(myLine(mine, 'to_do'), 'Asked by Jose Reyes · Needed by Mar 11, 2027');
    assert.equal(myLine(mine, 'asked'), 'Asked of Pia Lim · Needed by Mar 11, 2027');
    const filled = { ...mine, state: 'filled', ended_at: '2027-03-05T01:00:00Z', ended_by: pia } as const;
    assert.equal(myLine(filled, 'asked'), 'Asked of Pia Lim');
    assert.equal(endedLine(mine), null);
    assert.equal(endedLine(filled), `Filed by Pia Lim, ${formatTime(filled.ended_at)}`);
    assert.equal(endedLine({ ...filled, state: 'cancelled' }), `Cancelled by Pia Lim, ${formatTime(filled.ended_at)}`);
});

test('the address opens the form for a request that is still open', () => {
    assert.equal(attachUrl(mine), '/projects/P1?request=R1');
    assert.equal(answered('/projects/P1?request=R1', [open]), open);
    assert.equal(answered('/projects/P1?request=R2', [open]), null);
    assert.equal(answered('/projects/P1', [open]), null);
});

test('a checklist counts what is there', () => {
    assert.equal(progress([type('there'), type('expired'), type('missing')]), '1 of 3 there.');
    assert.equal(progress([type('there')]), 'Everything on it is there.');
});

test('a Version that waits for approval says which step it is (W10.1)', () => {
    const one = { document: 'D', title: 'Lease', number: 2, type_name: 'Contract', asked_by: { kind: 'member', name: 'Jose Cruz' } as const, asked_at: '2026-12-28T08:00:00Z', step: 1, steps: 2 };
    assert.equal(approveLine(one), 'v2 · Contract · Step 1 of 2 · Asked for by Jose Cruz, Dec 28, 2026');
    assert.equal(approveLine({ ...one, steps: 1 }), 'v2 · Contract · Asked for by Jose Cruz, Dec 28, 2026');
});
