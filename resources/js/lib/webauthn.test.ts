// W1.6: passkey JSON both ways, the way the server's webauthn-rs reads it.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
    credentialJson,
    deviceName,
    firstErrors,
    fromBase64Url,
    promptFailure,
    toBase64Url,
    toCreationOptions,
    toRequestOptions,
} from './webauthn.ts';

const bytes = (...values: number[]) => new Uint8Array(values).buffer;
const list = (buffer: ArrayBuffer | BufferSource) =>
    [...new Uint8Array(buffer instanceof ArrayBuffer ? buffer : (buffer as ArrayBufferView).buffer)];

test('base64url has no padding and uses - and _', () => {
    assert.equal(toBase64Url(bytes(0xfb, 0xff, 0xbf)), '-_-_');
    assert.equal(toBase64Url(bytes(1)), 'AQ');
    assert.deepEqual(list(fromBase64Url('-_-_')), [0xfb, 0xff, 0xbf]);
    assert.deepEqual(list(fromBase64Url('AQ')), [1]);
});

test('every byte survives the round trip', () => {
    const all = new Uint8Array(256).map((_, i) => i);
    assert.deepEqual(list(fromBase64Url(toBase64Url(all))), [...all]);
});

test('creation options get binary challenge, user id and excluded ids', () => {
    const options = toCreationOptions({
        publicKey: {
            rp: { id: 'localhost', name: 'Recordant' },
            user: { id: 'AQI', name: 'ana@example.test', displayName: 'Ana' },
            challenge: 'AwQ',
            pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
            excludeCredentials: [{ type: 'public-key', id: 'BQY' }],
            authenticatorSelection: { userVerification: 'required' },
        },
    });
    assert.deepEqual(list(options.challenge), [3, 4]);
    assert.deepEqual(list(options.user.id), [1, 2]);
    assert.equal(options.user.name, 'ana@example.test');
    const excluded = options.excludeCredentials?.[0];
    assert.ok(excluded);
    assert.deepEqual(list(excluded.id), [5, 6]);
    assert.equal(options.rp.name, 'Recordant');
    assert.equal(options.authenticatorSelection?.userVerification, 'required');
});

test('request options get binary challenge and allowed ids', () => {
    const options = toRequestOptions({
        publicKey: { challenge: 'AwQ', rpId: 'localhost', allowCredentials: [{ type: 'public-key', id: 'BQY' }] },
    });
    assert.deepEqual(list(options.challenge), [3, 4]);
    const allowed = options.allowCredentials?.[0];
    assert.ok(allowed);
    assert.deepEqual(list(allowed.id), [5, 6]);
    assert.equal(options.rpId, 'localhost');
});

test('a new passkey is sent with its attestation and transports', () => {
    const json = credentialJson({
        id: 'BQY',
        rawId: bytes(5, 6),
        type: 'public-key',
        response: { clientDataJSON: bytes(1), attestationObject: bytes(2), getTransports: () => ['internal'] },
        getClientExtensionResults: () => ({}),
    });
    assert.deepEqual(json, {
        id: 'BQY',
        rawId: 'BQY',
        type: 'public-key',
        extensions: {},
        response: { attestationObject: 'Ag', clientDataJSON: 'AQ', transports: ['internal'] },
    });
});

test('a sign-in is sent with its signature and user handle', () => {
    const json = credentialJson({
        id: 'BQY',
        rawId: bytes(5, 6),
        type: 'public-key',
        response: { clientDataJSON: bytes(1), authenticatorData: bytes(2), signature: bytes(3), userHandle: null },
        getClientExtensionResults: () => ({}),
    });
    assert.deepEqual(json.response, { authenticatorData: 'Ag', clientDataJSON: 'AQ', signature: 'Aw', userHandle: null });
});

test('a cancelled prompt says so and offers another way', () => {
    const cancelled = Object.assign(new Error('x'), { name: 'NotAllowedError' });
    assert.match(promptFailure(cancelled), /cancelled or timed out/);
    assert.match(promptFailure(new Error('x')), /could not use a passkey/);
});

test('a passkey is first named after its device', () => {
    assert.equal(deviceName('Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)'), 'iPhone');
    assert.equal(deviceName('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)'), 'Mac');
    assert.equal(deviceName('Mozilla/5.0 (Windows NT 10.0; Win64; x64)'), 'Windows computer');
    assert.equal(deviceName('Mozilla/5.0 (Linux; Android 15)'), 'Android phone');
    assert.equal(deviceName('curl'), 'My passkey');
});

test('a validation error keeps its first message per field, so re-entry can be asked for', () => {
    const body = {
        message: 'Enter your password to continue.',
        errors: { reentry: ['Enter your password to continue.', 'second'], name: 'Too long' },
    };
    assert.deepEqual(firstErrors(body), { reentry: 'Enter your password to continue.', name: 'Too long' });
    assert.deepEqual(firstErrors({ message: 'Unauthenticated.' }), {});
    assert.deepEqual(firstErrors(null), {});
    assert.deepEqual(firstErrors({ errors: { reentry: [42] } }), {});
});
