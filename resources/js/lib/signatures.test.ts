// W2.11 (D-159): what the app says about a PDF's digital signature.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { signatureLine } from './signatures.ts';

test('a signature is said to be there, never to be valid', () => {
    assert.equal(signatureLine('signed'), 'Contains a digital signature');
    assert.equal(signatureLine('not_checked'), 'Not checked for a digital signature');
});
