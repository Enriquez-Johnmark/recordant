// Comments on a Document and the people they mention (W10.6, D-230).
import type { Who } from './document-page.ts';

export type Person = {
    id: number;
    name: string;
    /** Only where another has the same name. */
    email: string | null;
};

export type Comment = {
    id: string;
    by: Who;
    at: string;
    /** None once it was deleted. */
    says: string | null;
    /** The names it mentions, each after an @ in what it says. */
    mentions: string[];
    can_delete: boolean;
};

export type Comments = {
    /** The newest, the oldest of them first. */
    comments: Comment[];
    /** How many to ask for to see earlier ones. */
    more: number | null;
    /** Whom one can mention: everyone who works in the company. */
    people: Person[];
};

export const LONGEST = 2000;
/** How many people the list offers at once. */
const OFFERED = 6;

/** An @ being typed: where it stands, and what follows it up to the caret. */
export type Asked = { start: number; name: string };

/** The mention being typed at `caret`, or null when there is none. */
export function askedAt(text: string, caret: number): Asked | null {
    const start = text.lastIndexOf('@', caret - 1);
    if (start < 0 || caret <= start) return null;
    // An @ inside a word is part of an email address.
    if (start > 0 && !/[\s(]/.test(text.charAt(start - 1))) return null;
    const name = text.slice(start + 1, caret);
    return name.includes('\n') || name.startsWith(' ') ? null : { start, name };
}

/** Whom to offer: those with a part of their name that starts as was typed. */
export function offered(people: readonly Person[], typed: string): Person[] {
    const wanted = typed.toLowerCase();
    return people.filter(({ name }) => {
        const has = name.toLowerCase();
        // The whole of it was typed or chosen, so there is nothing to offer.
        return wanted !== has && (has.startsWith(wanted) || has.includes(` ${wanted}`));
    }).slice(0, OFFERED);
}

/** The text with the mention that was asked for in it, and where the caret goes. */
export function withMention(text: string, asked: Asked, caret: number, name: string): { text: string; caret: number } {
    const before = `${text.slice(0, asked.start)}@${name} `;
    return { text: before + text.slice(caret).replace(/^ /, ''), caret: before.length };
}

/** The pieces of `text`, those that are an @ and one of `names` apart. */
export function pieces(text: string, names: readonly string[]): { text: string; mention: boolean }[] {
    // The longest first, so that Ana Cruz-Lim is not Ana Cruz.
    const known = [...new Set(names)].toSorted((a, b) => b.length - a.length);
    const found: { text: string; mention: boolean }[] = [];
    let plain = '';
    for (let at = 0; at < text.length;) {
        const name = text[at] === '@' ? known.find((one) => text.startsWith(one, at + 1)) : undefined;
        if (name === undefined) {
            plain += text[at];
            at += 1;
            continue;
        }
        if (plain !== '') found.push({ text: plain, mention: false });
        plain = '';
        found.push({ text: `@${name}`, mention: true });
        at += name.length + 1;
    }
    if (plain !== '') found.push({ text: plain, mention: false });
    return found;
}

/** The ids of those `text` mentions. Of two with one name it is whoever was `chosen` from the list, or both. */
export function mentioned(text: string, people: readonly Person[], chosen: readonly number[]): number[] {
    const names = new Set(pieces(text, people.map(({ name }) => name)).filter(({ mention }) => mention).map((one) => one.text.slice(1)));
    return [...names].flatMap((name) => {
        const all = people.filter((person) => person.name === name).map(({ id }) => id);
        const those = all.filter((id) => chosen.includes(id));
        return those.length > 0 ? those : all;
    });
}
