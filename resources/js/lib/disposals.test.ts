import assert from 'node:assert/strict';
import { test } from 'node:test';
import { allowedLine, approvalLine, decidedLine, documents, longestLabel, preparedLine, secondLine, type Summary } from './disposals.ts';

const waits: Summary = { id: '1', state: 'prepared', prepared_by: 'Maria Santos', prepared_at: '2026-12-29T18:00:00Z', decided_by: null, decided_at: null, alone: false, documents: 1 };
const rule = { years: 10, from: 'project_closed', source: 'R.A. 1' } as const;
const allowed = { type_name: 'Contract', rule, counted_from: '2011-01-05', until: '2021-01-05' };
const line = { id: '1', title: 'Lease', folder: 'Contracts', allowed, versions: [] };

test('a disposal says who prepared and who decided it, on the day in Manila', () => {
    assert.equal(preparedLine(waits), 'Prepared by Maria Santos on Dec 30, 2026');
    assert.equal(decidedLine(waits), null);
    const done = { ...waits, state: 'done', decided_by: null, decided_at: '2026-12-31T18:00:00Z' } as const;
    assert.equal(decidedLine(done), 'Approved by someone who left on Jan 1, 2027');
    assert.equal(decidedLine({ ...done, state: 'cancelled', decided_by: 'Jose' }), 'Cancelled by Jose on Jan 1, 2027');
    assert.match(secondLine(true), /^The same person prepared and approved it/);
    assert.equal(secondLine(false), 'One admin prepared it and another approved it.');
});

test('whoever looks reads who can approve it', () => {
    const told = (lines: (typeof line | (Omit<typeof line, 'allowed'> & { allowed: null }))[], may: boolean, approvers: string[]) => approvalLine({ lines, may_approve: may, approvers });
    assert.match(told([line], false, ['Ana', 'Jose']), /^Another admin has to approve it: Ana, Jose\./);
    assert.match(told([line], true, []), /^No other admin manages all of its Folders/);
    assert.equal(told([line], true, ['Ana']), 'Approving deletes these Documents for good.');
    assert.match(told([{ ...line, allowed: null }], false, ['Ana']), /^Nothing in it can be disposed of/);
    assert.equal(told([{ ...line, allowed: null }, line], true, ['Ana']), 'Approving deletes these Documents for good.');
});

test('what allows a Document to go, and how many there are', () => {
    assert.equal(allowedLine(allowed, 'Matter'), 'Was to be kept until Jan 5, 2021: 10 years from the day its Matter closed');
    assert.equal(documents(1), '1 Document');
    assert.equal(documents(1200), '1,200 Documents');
    assert.equal(longestLabel(100), 'Prepare all of them');
    assert.equal(longestLabel(101), 'Prepare the 100 past the longest');
});
