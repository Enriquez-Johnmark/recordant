// W1.6: what Copy and Download give the person.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { recoveryCodesText } from './recovery-codes.ts';

test('the codes come one a line, after a heading, ending with a newline', () => {
    assert.equal(
        recoveryCodesText(['k7m2p-x9q4t', 'abcde-fghjk']),
        'Recordant recovery codes\nEach code signs you in once.\n\nk7m2p-x9q4t\nabcde-fghjk\n',
    );
});
