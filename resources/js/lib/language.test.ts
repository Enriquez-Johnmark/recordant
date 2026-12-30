import assert from 'node:assert/strict';
import { afterEach, test } from 'node:test';
import { createElement as h, Fragment } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { said, saidWith, sentence } from './language.ts';

const speak = (words: Record<string, string>) => Object.assign(globalThis, { recordantWords: words });
afterEach(() => Object.assign(globalThis, { recordantWords: undefined }));

const read = (text: string) => renderToStaticMarkup(h('p', null, sentence(text, h(Fragment, null, 'Tap ', h('b', { className: 'big' }, 'Send'), ' before ', 'Friday', ' '))));

test('without Filipino everything is as written', () => {
    assert.equal(said('Inbox'), 'Inbox');
    assert.equal(saidWith('{0} of {1}', [2, 3]), '2 of 3');
    assert.equal(read('Tap <1>Send</1> before {3}'), '<p>Tap <b class="big">Send</b> before Friday </p>');
    speak({ Other: 'Iba' });
    assert.equal(said('Inbox'), 'Inbox');
});

test('a value goes where Filipino has it, as it is', () => {
    speak({ '{0} asks {1}': 'Hinihingi kay {1} ni {0}' });
    assert.equal(saidWith('{0} asks {1}', ['Ana {1}', 'Jose']), 'Hinihingi kay Jose ni Ana {1}');
});

test('a link or bold word keeps what it is, with other words in another place', () => {
    speak({ 'Tap <1>Send</1> before {3}': 'Bago ang {3}, i-tap ang <1>Ipadala</1>.' });
    assert.equal(read('Tap <1>Send</1> before {3}'), '<p>Bago ang Friday, i-tap ang <b class="big">Ipadala</b>. </p>');
});

test('a name with a mark-up in it stays a text', () => {
    speak({ 'Tap <1>Send</1> before {3}': '{3}: <1>Ipadala</1>' });
    const page = renderToStaticMarkup(h('p', null, sentence('Tap <1>Send</1> before {3}', h(Fragment, null, 'Tap ', h('b', null, 'Send'), ' before ', '<i>x</i>'))));
    assert.equal(page, '<p>&lt;i&gt;x&lt;/i&gt;: <b>Ipadala</b></p>');
});
