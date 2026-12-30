// The words of the screens that the guide names (W8.8, D-260). In its pages
// bold is a word of a screen and nothing else, so each has to be one the app
// has: whoever renames a button changes the guide in the same piece of work.
// What stands in quotation marks is what the app says, whole or in part, or an
// example of ours, which EXAMPLES names.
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
        // A longer text of the server goes on over the next line after a backslash.
        for (const [, text] of read(file).matchAll(/"((?:[^"\\\n]|\\[^\n]|\\\n\s*)+)"/g)) texts.add(plain((text ?? '').replace(/\\\n\s*/g, '')));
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

/** What someone could type or be called, in quotation marks because it is an example. */
const EXAMPLES = ['Supplier papers', 'Lease, Unit 3B', 'Mabini Building', 'Work laptop', 'Records clerk', 'Tax audit 2026'];
/** What the framework's own page for a missing address says. */
const OF_THE_FRAMEWORK = ['Not Found'];

/** What stands in quotation marks in a page, without the mark or the dots that end it. */
const quoted = (text: string) => [...text.matchAll(/"([^"\n]+)"/g)].map(([, words]) => plain(words ?? '').replace(/[\s.,…]+$/, ''));
const isSaid = (texts: Set<string>, words: string) => {
    const wanted = [words, words.replace(/\bv1\b/, 'v{0}')].map((text) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
    const whole = new RegExp(`(?<![\\w'])(?:${wanted.join('|')})(?![\\w'])`);
    return [...texts].some((text) => whole.test(text));
};

test('every sentence the guide says the app shows is one it has', () => {
    const texts = said();
    const gone = globSync('docs/guide/*/*.md', { cwd: root }).toSorted()
        .flatMap((file) => quoted(read(file)).filter((words) => ![...EXAMPLES, ...OF_THE_FRAMEWORK].includes(words) && !isSaid(texts, words)).map((words) => `${file}: ${words}`));
    assert.deepEqual(gone, [], 'the app does not say this: correct the guide, or name it in EXAMPLES when it is an example of ours');
});

test('a word that is only part of a text, or was renamed, is not there', () => {
    const texts = new Set(['File document', 'What it is.', 'Contacts and {0}', plain('Mark {1} Official')]);
    assert.deepEqual(named('Choose **File document**, then **Not a button:** or **File**.'), ['File document', 'Not a button', 'File']);
    assert.deepEqual(['File document', 'What it is', 'Contacts and Projects', 'Mark v1 Official', 'File', 'Not a button', 'Mark it Official'].map((word) => isThere(texts, word)), [true, true, true, true, false, false, false]);
});

test('a sentence in quotation marks that was changed is not said', () => {
    const texts = new Set(['Hold placed. Nothing on it can be deleted.', 'Based on v{0}', 'Exported. {0} Documents']);
    assert.deepEqual(quoted('_What you should see:_ "Hold placed.", then "Exported. …" and **Export**.'), ['Hold placed', 'Exported']);
    assert.deepEqual(['Hold placed', 'Based on v1', 'Exported', 'Hold place', 'Hold made'].map((words) => isSaid(texts, words)), [true, true, true, false, false]);
});
