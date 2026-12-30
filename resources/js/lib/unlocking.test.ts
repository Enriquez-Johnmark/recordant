import assert from 'node:assert/strict';
import { test } from 'node:test';
import { virusInside, whyNotUnlocked } from './unlocking.ts';

test('each reason but a virus says what to do next', () => {
    const said = (['wrong_password', 'unreadable', 'too_large', 'too_late'] as const).map(whyNotUnlocked);
    assert.ok(said.every((one) => one !== null));
    assert.equal(new Set(said).size, 4);
    assert.match(said[0] ?? '', /does not open this file/);
    assert.equal(whyNotUnlocked('virus'), null);
    assert.equal(whyNotUnlocked(null), null);
});

test('a virus is named', () => {
    assert.equal(virusInside('Eicar', { state: 'failed', reason: 'virus', virus: 'Eicar', signed: false }), 'A virus was found in this file when it was unlocked (Eicar), so nobody can download it.');
    assert.match(virusInside('Eicar', null), /^A virus was found in this file \(Eicar\), so nobody can download it\..*every night/);
});
