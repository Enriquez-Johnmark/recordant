// The words of the screens that the guide names (W8.8, D-260). In its pages
// bold is a word of a screen and nothing else, so each has to be one the app
// has: whoever renames a button changes the guide in the same piece of work.
import assert from 'node:assert/strict';
import { globSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { textsOf } from '../../filipino/texts.mjs';

const root = path.resolve(import.meta.dirname, '../../..');
const read = (file: string) => readFileSync(path.join(root, file), 'utf8');
const plain = (text: string) => text.replace(/<\/?\d+>/g, '').replace(/\{\d+!?\}/g, '{0}').replaceAll('’', "'").trim();

/** Everything the app shows: the texts of its pages, and those it is sent. */
function said() {
    const texts = new Set<string>();
    for (const file of globSync('resources/js/**/*.{ts,tsx}', { cwd: root })) {
        if (file.endsWith('.test.ts')) continue;
        for (const { text } of textsOf(read(file), file).found) texts.add(plain(text));
    }
    for (const file of globSync('src/**/*.rs', { cwd: root })) {
        for (const [, text] of read(file).matchAll(/"((?:[^"\\\n]|\\.)+)"/g)) texts.add(plain(text ?? ''));
    }
    return texts;
}

/** The words in bold of a page, without the mark that ends their sentence. */
const named = (text: string) => [...text.matchAll(/\*\*([^*]+)\*\*/g)].map(([, word]) => plain(word ?? '').replace(/[:.]$/, ''));

/** A text of a screen with a value, which the guide writes out: v1 for a Version, and a company's usual word for its Projects. */
const withValue = (word: string) => word.replace(/\bv1\b|\bProjects$/, '{0}');
const isThere = (texts: Set<string>, word: string) => [word, `${word}.`, withValue(word)].some((text) => texts.has(text));

test('every button, menu item and page the guide names is one the app has', () => {
    const texts = said();
    const gone = globSync('docs/guide/*/*.md', { cwd: root }).toSorted()
        .flatMap((file) => named(read(file)).filter((word) => !isThere(texts, word)).map((word) => `${file}: ${word}`));
    assert.deepEqual(gone, [], 'not on any screen: correct the guide, or what is in bold is not a word of the app');
});

test('a word that is only part of a text, or was renamed, is not there', () => {
    const texts = new Set(['File document', 'What it is.', 'Contacts and {0}', plain('Mark {1} Official')]);
    assert.deepEqual(named('Choose **File document**, then **Not a button:** or **File**.'), ['File document', 'Not a button', 'File']);
    assert.deepEqual(['File document', 'What it is', 'Contacts and Projects', 'Mark v1 Official', 'File', 'Not a button', 'Mark it Official'].map((word) => isThere(texts, word)), [true, true, true, true, false, false, false]);
});
