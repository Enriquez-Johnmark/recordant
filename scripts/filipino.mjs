#!/usr/bin/env node
// What of the interface has no Filipino yet, and what is wrong with the lists
// (W15.9, D-253): `resources/filipino/words.json` for the pages and
// `answers.json` for what the server says. A text with `null` there stays as
// it is in Filipino.
//
// Usage: node scripts/filipino.mjs            fails when too much is missing, or a value has no place
//        node scripts/filipino.mjs --missing  each missing text with its files, as JSON
//        node scripts/filipino.mjs --tidy     takes out what nothing says any more
import { globSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { allAnswers, answers } from '../resources/filipino/answers.mjs';
import { isOurs, list } from '../resources/filipino/plugin.mjs';
import { textsOf } from '../resources/filipino/texts.mjs';

// A new page may come before its Filipino, and is shown in English until
// then. More than this at a time is a language nobody keeps up.
const FLOOR = 0.97;

const root = path.resolve(import.meta.dirname, '../resources/js');
const pages = new Map();
for (const file of globSync('**/*.{ts,tsx}', { cwd: root }).toSorted()) {
    if (!isOurs(file)) continue;
    for (const { text } of textsOf(readFileSync(path.join(root, file), 'utf8'), file).found) {
        if (!pages.has(text)) pages.set(text, new Set());
        pages.get(text).add(file);
    }
}
const marks = (text) => [...text.matchAll(/\{\d+!?\}|<\/?\d+>/g)].map(([mark]) => mark.replace('!', ''));
/** Whether a text has every value, link and bold word it needs, and none that is not there. */
const placed = {
    // A sentence on a page keeps each of them.
    pages: (text, filipino) => marks(text).toSorted().join() === marks(filipino).toSorted().join(),
    // A message may leave out a word of ours that Filipino has no use for.
    answers: (text, filipino) => marks(filipino).every((mark) => marks(text).includes(mark)),
};

for (const [what, file, places, fits] of [['texts of the pages', list, pages, placed.pages], ['messages of the server', answers, allAnswers(), placed.answers]]) {
    const words = JSON.parse(readFileSync(file, 'utf8'));
    const missing = [...places].filter(([text]) => !(text in words));
    const old = Object.keys(words).filter((text) => !places.has(text));
    if (process.argv.includes('--missing')) {
        console.log(JSON.stringify(Object.fromEntries(missing.map(([text, files]) => [text, [...files]])), null, 1));
        continue;
    }
    if (process.argv.includes('--tidy')) {
        writeFileSync(file, `${JSON.stringify(Object.fromEntries(Object.entries(words).filter(([text]) => places.has(text))), null, 4)}\n`);
        console.log(`${old.length} ${what} taken out.`);
        continue;
    }
    const have = places.size - missing.length;
    console.log(`${have} of ${places.size} ${what} have Filipino${old.length > 0 ? `, and ${old.length} in the list are said nowhere any more (--tidy)` : ''}.`);
    for (const [text, filipino] of Object.entries(words)) {
        if (filipino === null || fits(text, filipino)) continue;
        console.error(`not the same places for values, links and bold words: ${JSON.stringify(text)}`);
        process.exitCode = 1;
    }
    if (have < FLOOR * places.size) {
        console.error(`too many ${what} without Filipino (see --missing):\n${missing.map(([text]) => `  ${text}`).join('\n')}`);
        process.exitCode = 1;
    }
}
