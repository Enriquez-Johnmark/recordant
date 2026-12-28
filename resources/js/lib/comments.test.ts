import assert from 'node:assert/strict';
import { test } from 'node:test';
import { askedAt, mentioned, offered, pieces, withMention } from './comments.ts';

const person = (id: number, name: string, email: string | null = null) => ({ id, name, email });
const people = [person(1, 'Ana Cruz'), person(2, 'Ana Cruz-Lim'), person(3, 'Jose Reyes', 'jose@acme.test'), person(4, 'Jose Reyes', 'j.reyes@acme.test')];

test('an @ at the start of a word asks for someone', () => {
    assert.deepEqual(askedAt('Ask @an', 7), { start: 4, name: 'an' });
    assert.deepEqual(askedAt('@', 1), { start: 0, name: '' });
    assert.deepEqual(askedAt('(@ana c', 7), { start: 1, name: 'ana c' });
    // Before the caret alone.
    assert.deepEqual(askedAt('Ask @ana please', 6), { start: 4, name: 'a' });
    assert.equal(askedAt('Ask @ana', 4), null);
    assert.equal(askedAt('ana@acme.test', 13), null);
    assert.equal(askedAt('@ ana', 5), null);
    assert.equal(askedAt('@ana\nand then', 9), null);
    assert.equal(askedAt('', 0), null);
});

const names = (typed: string) => offered(people, typed).map(({ id }) => id);

test('it offers those whose name or surname starts so', () => {
    assert.deepEqual(names('AN'), [1, 2]);
    assert.deepEqual(names('rey'), [3, 4]);
    assert.deepEqual(names('na'), []);
    assert.deepEqual(names('ana cruz'), [2]);
    assert.equal(offered(Array.from({ length: 9 }, (_, id) => person(id, `Ben ${id}`)), '').length, 6);
});

test('choosing one writes the name and goes on after it', () => {
    const text = 'Ask @an about it';
    assert.deepEqual(withMention(text, { start: 4, name: 'an' }, 7, 'Ana Cruz'), { text: 'Ask @Ana Cruz about it', caret: 14 });
    assert.deepEqual(withMention('@', { start: 0, name: '' }, 1, 'Ana Cruz'), { text: '@Ana Cruz ', caret: 10 });
});

test('a mention stands apart from the text, the longest name first', () => {
    assert.deepEqual(pieces('Hi @Ana Cruz-Lim, @Ana Cruz!', ['Ana Cruz', 'Ana Cruz-Lim']), [
        { text: 'Hi ', mention: false },
        { text: '@Ana Cruz-Lim', mention: true },
        { text: ', ', mention: false },
        { text: '@Ana Cruz', mention: true },
        { text: '!', mention: false },
    ]);
    assert.deepEqual(pieces('a@b.test', []), [{ text: 'a@b.test', mention: false }]);
    assert.deepEqual(pieces('', ['Ana Cruz']), []);
});

test('whom a text mentions', () => {
    assert.deepEqual(mentioned('@Ana Cruz-Lim and @Ana Cruz and @Ana Cruz', people, []), [2, 1]);
    assert.deepEqual(mentioned('Nobody', people, [1]), []);
    assert.deepEqual(mentioned('@Jose Reyes', people, [4]), [4]);
    assert.deepEqual(mentioned('@Jose Reyes', people, []), [3, 4]);
});
