import assert from 'node:assert/strict';
import { test } from 'node:test';
import { type Hold, holdLine, holdNames, itemLine } from './holds.ts';

const hold: Hold = { id: '1', name: 'Cruz case', reason: 'Why', placed_by: 'Maria', placed_at: '2026-12-28T01:00:00Z', released: null, items: [], documents: 1200 };

const named = (...names: string[]) => holdNames(names.map((name) => ({ id: name, name })));

test('a hold says what is on it, and no name the reader may not know', () => {
    assert.equal(itemLine({ what: 'document', id: '1', name: 'Lease' }, 'Matter'), 'Lease');
    assert.equal(itemLine({ what: 'document', id: '1', name: null }, 'Matter'), 'A Document you can’t open now');
    assert.equal(itemLine({ what: 'folder', id: '1', name: 'Legal / Cases' }, 'Matter'), 'Legal / Cases, with everything in it');
    assert.equal(itemLine({ what: 'folder', id: '1', name: null }, 'Matter'), 'A Folder you can’t open, with everything in it');
    assert.equal(itemLine({ what: 'contact', id: '1', name: 'Ana Cruz' }, 'Matter'), 'Every Document linked to Ana Cruz');
    assert.equal(itemLine({ what: 'project', id: '1', name: null }, 'Matter'), 'Every Document linked to one Matter');
});

test('it says who placed it, how many Documents the reader can open, and who released it', () => {
    assert.match(holdLine(hold), /^Placed by Maria on Dec 28, 2026.*\. You can open 1,200 of the Documents on it now\.$/);
    assert.match(holdLine({ ...hold, documents: 0, placed_by: null }), /^Placed by someone who has left on .* You can open none of the Documents/);
    assert.match(holdLine({ ...hold, released: { by: 'Ben', at: '2027-01-02T01:00:00Z', reason: 'Settled' } }), /Released by Ben on Jan 2, 2027.*\.$/);
    assert.doesNotMatch(holdLine({ ...hold, released: { by: 'Ben', at: '2027-01-02T01:00:00Z', reason: 'Settled' } }), /can open/);
});

test('several holds are named in one line', () => {
    assert.equal(named('A'), '“A”');
    assert.equal(named('A', 'B', 'C'), '“A”, “B” and “C”');
});
