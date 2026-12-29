import assert from 'node:assert/strict';
import { test } from 'node:test';
import { captureSaid } from './captures.ts';

test('how a file arrived is said in words', () => {
    assert.equal(captureSaid({ channel: 'person', sent_from: 'Chrome on Windows' }), 'Sent from Chrome on Windows');
    assert.equal(captureSaid({ channel: 'template', sent_from: 'Edge on Windows' }), 'Made from a template, in Edge on Windows');
    assert.equal(captureSaid({ channel: 'import', sent_from: 'Safari on macOS' }), 'Sent in an import, from Safari on macOS');
    assert.equal(captureSaid({ channel: 'connection', sent_from: 'Accounting' }), 'Sent by the connection “Accounting”');
    assert.equal(captureSaid({ channel: 'portal', sent_from: 'Nina Uy (nina@client.test)' }), 'Sent in the client portal by Nina Uy (nina@client.test), who is outside the company');
});
