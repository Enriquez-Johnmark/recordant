// Puts a look-up around each text of ours that has Filipino (W15.9, D-253).
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { textsOf } from './texts.mjs';

const root = path.resolve(import.meta.dirname, '../js');
export const list = path.join(import.meta.dirname, 'words.json');

/** Our staff’s pages and the reference for programmers stay in English. */
export const isOurs = (file) => /\.tsx?$/.test(file) && !/\.test\.ts$|^(?:components\/ui|lib\/testing|pages\/console)\/|^(?:lib\/(?:language|api-reference|search-watch)|filipino|pages\/ApiReference)\.tsx?$/.test(file);

export const wordsOf = () => JSON.parse(readFileSync(list, 'utf8'));

export default function filipino() {
    let words = {};
    return {
        name: 'recordant-filipino',
        enforce: 'pre',
        buildStart() {
            words = wordsOf();
            this.addWatchFile(list);
        },
        transform(code, id) {
            const file = path.relative(root, id.replace(/\?.*$/, ''));
            if (file.startsWith('..') || !isOurs(file)) return null;
            const { code: out } = textsOf(code, id, (text) => typeof words[text] === 'string');
            return out.hasChanged() ? { code: out.toString(), map: out.generateMap({ hires: 'boundary' }) } : null;
        },
    };
}
