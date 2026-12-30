// What the server says to a person: messages, refusals and what is wrong with
// a form (W15.9, D-253). They are written in English in `src/` as before; the
// browser finds the Filipino of one by its words (`lib/answers.ts`). This
// finds them, so that `scripts/filipino.mjs` knows which have none.
import { globSync, readFileSync } from 'node:fs';
import path from 'node:path';

const root = path.resolve(import.meta.dirname, '../../src');
export const answers = path.join(import.meta.dirname, 'answers.json');

/** Our staff’s commands and pages, alerts, documents we make, and the words of the Activity log. */
const NOT_ANSWERS = /^(?:console|packs|evidence|disposals|splitting|templates)\/|^(?:activity_words|alerts|bin|console|evidence|exports?|leaving|ledger|mail|pdfa|production|restore_checks|servers|testing)\.rs$|^http\/handlers\/(?:companies|console|console_packs)\.rs$/;

/** What the framework says of a field, as far as our forms have its rules. */
const FRAMEWORK = [
    'The {0} field is required.', 'The {0} field must be accepted.', 'The {0} field is invalid.', 'The selected {0} is invalid.',
    'The {0} field must be a valid email address.', 'The {0} field confirmation does not match.',
    'The {0} field must not be greater than {1} characters.', 'The {0} field must be at least {1} characters.',
    'The {0} field must not be greater than {1} kilobytes.', 'The {0} field must have one of the following extensions: {1}.', 'The {0} file must have a .csv extension.',
    'The {0} field must not have more than {1} items.', 'The {0} field must be at least {1}.', 'The {0} field must be between {1} and {2}.',
    'The {0} field must be an integer.', 'The {0} field must be a number.', 'The {0} field must be a string.', 'The {0} field must be a valid date.', 'The {0} field must be a valid ULID.',
    'This action is unauthorized.', 'Too Many Attempts.', 'Not Found', 'Forbidden', 'Page Expired', 'Too Many Requests', 'Server Error', 'Service Unavailable',
];

/** What Rust makes of a literal, with a place `{0}` for each value. */
function written(raw) {
    let at = 0;
    return raw.replace(/\\\r?\n\s*/g, '').replaceAll('\\"', '"').replace(/\\u\{(\w+)\}/g, (_, code) => String.fromCodePoint(Number.parseInt(code, 16)))
        .replace(/\{[^{}]*\}/g, () => `{${at++}}`);
}

/** Every sentence in a file of the server that could be said to a person. */
export function answersIn(source) {
    const code = source
        .replace(/#\[cfg\(test\)\][\s\S]*$/, '')
        .replace(/^\s*\/\/.*$/gm, '')
        // For whoever reads our own logs.
        .replace(/\b(?:error|warn|info|debug|panic|bail|expect|unreachable|assert\w*|report\w*|raise\w*)!?\(\s*(?:\w+(?:: *| *= *)[^, ][^,]*, *)*"(?:[^"\\]|\\[\s\S])*"/g, '');
    return [...code.matchAll(/"((?:[^"\\]|\\[\s\S])*)"/g)].map(([, raw]) => written(raw))
        .filter((text) => /^[A-Z“{].* .*[.?!]$/.test(text) && /\p{Ll}{2}/u.test(text) && !/\\n|SELECT|INSERT|UPDATE |\$1|::|https?:\/\//.test(text));
}

export function allAnswers() {
    const places = new Map(FRAMEWORK.map((text) => [text, new Set(['the framework'])]));
    for (const file of globSync('**/*.rs', { cwd: root }).toSorted()) {
        if (NOT_ANSWERS.test(file)) continue;
        for (const text of answersIn(readFileSync(path.join(root, file), 'utf8'))) places.set(text, (places.get(text) ?? new Set()).add(`src/${file}`));
    }
    return places;
}
