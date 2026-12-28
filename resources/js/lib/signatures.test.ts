// W2.11 (D-159), W14.9 (D-227): what the app says about a PDF's digital signature.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { signatureSaid } from './signatures.ts';

test('a signature is said to be there and intact or not, never to be valid', () => {
    const lines = {
        intact: ['Digital signature intact', false],
        added_to: ['Added to after signing', true],
        changed: ['Digital signature not intact', true],
        unclear: ['Digital signature could not be checked', true],
        signed: ['Contains a digital signature', false],
        not_checked: ['Not checked for a digital signature', false],
    } as const;
    for (const [signature, [line, careful]] of Object.entries(lines)) {
        const said = signatureSaid(signature as keyof typeof lines);
        assert.equal(said.line, line);
        assert.equal(said.careful, careful, line);
        assert.doesNotMatch(`${said.line} ${said.meaning}`, /valid/i);
    }
});

test('who signed is never vouched for', () => {
    for (const signature of ['intact', 'added_to'] as const) {
        assert.match(signatureSaid(signature).meaning ?? '', /doesn’t check who signed/);
    }
});
