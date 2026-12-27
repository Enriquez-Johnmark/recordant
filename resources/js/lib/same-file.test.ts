import assert from 'node:assert/strict';
import { test } from 'node:test';
import { elsewhereLine, placeLine } from './same-file.ts';

const also = (titles: string[], hidden = false, inbox = false) => elsewhereLine({ titles, hidden, inbox });

test('an admin reads where the file stays, and that one is out of their sight', () => {
    assert.equal(also(['Lease']), 'The same file is also in “Lease”. It stays there.');
    assert.equal(also(['A', 'B', 'C']), 'The same file is also in “A”, “B” and “C”. It stays there.');
    assert.equal(also(['A', 'B', 'C', 'D', 'E']), 'The same file is also in “A”, “B”, “C” and 2 more. It stays there.');
    assert.equal(also([], false, true), 'The same file is also in an Inbox item. It stays there.');
    const closed = 'a Document you can’t open. It stays there. Whoever manages that Document’s Folder decides about it.';
    assert.equal(also([], true), `The same file is also in ${closed}`);
    assert.equal(also(['A'], true, true), `The same file is also in “A”, an Inbox item and ${closed}`);
});

test('where the other one is', () => {
    assert.equal(placeLine({ folder: 'Finance / Leases', place: 'filed' }), 'In Finance / Leases');
    assert.equal(placeLine({ folder: 'Finance / Leases', place: 'trash' }), 'In Trash, from Finance / Leases');
    assert.equal(placeLine({ folder: null, place: 'inbox' }), 'Also waiting in your Inbox');
});
