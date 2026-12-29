// The Search page (W4.6, D-204): what the server found, the form it is asked
// with, and what the page says about both. The form is posted, so what
// someone types is in no address (D-067).
import { CURRENCIES } from './document-types.ts';
import type { Fact } from './facts.ts';
import { formatAmount, formatCount, formatDay } from './format.ts';

export type Asked = {
    text: string | null;
    as_typed: boolean;
    /** Older Versions too (W9.3). */
    history: boolean;
    type: string | null;
    folder: string | null;
    contact: string | null;
    project: string | null;
    dated_from: string | null;
    dated_to: string | null;
    currency: string | null;
    amount_from: string | null;
    amount_to: string | null;
    status: string | null;
    sort: string | null;
    page: number | null;
    /** The day the Facts were true on (W14.18); today when null. */
    true_on: string | null;
};

export type VersionState = 'draft' | 'official' | 'superseded' | 'withdrawn';

export type Snippet = {
    version: number;
    state: VersionState;
    page: number;
    parts: { text: string; found: boolean }[];
    more_before: boolean;
    more_after: boolean;
};

export type Result = {
    id: string;
    title: string;
    type_name: string;
    folder: string;
    reference: string | null;
    document_date: string | null;
    amount: string | null;
    currency: string | null;
    expired: boolean;
    official: boolean;
    waiting_draft: number | null;
    snippet: Snippet | null;
};

/** One choice of a filter; counted for the person asking, once something was searched for. */
export type Choice = { id: string; name: string; documents?: number };

export type Answer = {
    asked: Asked;
    /** A word that was read as a Document type (D-023). */
    read_as: { text: string; type_name: string } | null;
    /** The words looked for in the other language too, Filipino or English (W9.4). */
    also: { text: string; words: string[] }[];
    /** Nothing was found, and this, with fewer letters wrong, finds some. */
    meant: string | null;
    documents: Result[];
    total: number;
    types: Choice[];
    folders: Choice[];
};

/** The Facts a search found, the best first (W14.18, D-246). */
export type FoundFacts = { on: string; /** They stand above the Documents, and below them otherwise. */ sure: boolean; facts: Fact[] };

/** Of which day they are, or null when nothing is to be said: none was found, and nobody asked for a day. */
export function factsTitle(found: FoundFacts | null, asked: Asked | undefined): string | null {
    if (!found || (found.facts.length === 0 && !asked?.true_on)) return null;
    return asked?.true_on ? `Facts true on ${formatDay(found.on)}` : 'Facts true today';
}

export const STATUSES = [
    { value: 'official', label: 'Has an Official Version' },
    { value: 'no_official', label: 'No Official Version' },
    { value: 'waiting_draft', label: 'A Draft is waiting' },
    { value: 'expired', label: 'Expired' },
] as const;

export const SORTS = [
    { value: 'best', label: 'Best match' },
    { value: 'newest', label: 'Newest first' },
    { value: 'oldest', label: 'Oldest first' },
    { value: 'title', label: 'Title, A to Z' },
] as const;

/** The form, all as text: '' for what is not asked for. */
export type SearchForm = {
    text: string;
    as_typed: string;
    history: string;
    type: string;
    folder: string;
    contact: string;
    project: string;
    dated_from: string;
    dated_to: string;
    currency: string;
    amount_from: string;
    amount_to: string;
    status: string;
    sort: string;
    page: string;
    true_on: string;
};

export const NOTHING: SearchForm = {
    text: '', as_typed: '', history: '', type: '', folder: '', contact: '', project: '', dated_from: '', dated_to: '', currency: '', amount_from: '', amount_to: '', status: '', sort: '', page: '', true_on: '',
};

/** The form as `asked` was: what the server applied, not what was typed wrong. */
export function formOf(asked: Asked | null): SearchForm {
    if (!asked) return NOTHING;
    const noAmount = asked.amount_from === null && asked.amount_to === null;
    return {
        text: asked.text ?? '',
        as_typed: asked.as_typed ? 'yes' : '',
        history: asked.history ? 'yes' : '',
        type: asked.type ?? '',
        folder: asked.folder ?? '',
        contact: asked.contact ?? '',
        project: asked.project ?? '',
        dated_from: asked.dated_from ?? '',
        dated_to: asked.dated_to ?? '',
        // The server adds pesos to an amount without a currency.
        currency: noAmount || asked.currency !== CURRENCIES[0] ? asked.currency ?? '' : '',
        amount_from: asked.amount_from ?? '',
        amount_to: asked.amount_to ?? '',
        status: asked.status ?? '',
        sort: asked.sort ?? '',
        page: '',
        true_on: asked.true_on ?? '',
    };
}

/** The filters under "More filters". */
const FURTHER = ['contact', 'project', 'amount_from', 'amount_to', 'currency', 'true_on'] as const satisfies readonly (keyof SearchForm)[];
const FILTERS = ['type', 'folder', 'status', 'dated_from', 'dated_to', ...FURTHER] as const satisfies readonly (keyof SearchForm)[];

/** How many filters `form` has in use, and how many of them are under "More filters". */
export function inUse(form: SearchForm): { all: number; further: number } {
    const used = (keys: readonly (keyof SearchForm)[]) => keys.filter((key) => form[key] !== '').length;
    return { all: used(FILTERS), further: used(FURTHER) };
}

export function withoutFilters(form: SearchForm): SearchForm {
    return { ...form, ...Object.fromEntries(FILTERS.map((key) => [key, ''])) };
}

/**
 * What to send for `form` after `answer`. The type that a word such as "OR"
 * was read as goes with that word; choosing every type after it means the
 * word itself.
 */
export function toSend(form: SearchForm, answer: Answer | null): SearchForm {
    if (!answer) return form;
    const before = formOf(answer.asked);
    if (form.text.trim() !== before.text.trim()) {
        return { ...form, as_typed: '', type: answer.read_as && form.type === before.type ? '' : form.type };
    }
    return answer.read_as && form.type === '' ? { ...form, as_typed: 'yes' } : form;
}

const NUMBER = /^[\d,]*\d[\d,]*(\.\d{1,2})?$/;

/** What is wrong with the amounts typed; the server drops what it cannot read. */
export function problemsOf(form: SearchForm): Partial<Record<'amount_from' | 'amount_to', string>> {
    const problems: Partial<Record<'amount_from' | 'amount_to', string>> = {};
    for (const key of ['amount_from', 'amount_to'] as const) {
        const value = form[key].trim();
        if (value !== '' && !NUMBER.test(value)) problems[key] = 'Enter an amount, such as 1,234.50.';
    }
    return problems;
}

/** What is said of the words that were looked for in the other language too. */
export function alsoLine(also: Answer['also']): string {
    const each = also.map(({ text, words }) => `“${text}” also finds ${words.map((word) => `“${word}”`).join(', ')}`);
    return `${each.join('; ')}.`;
}

export function resultLine(total: number): string {
    if (total === 0) return 'No results';
    return total === 1 ? '1 result' : `${formatCount(total)} results`;
}

/** What a choice of a filter reads as, with its count when there is one. */
export function choiceLabel({ name, documents }: Choice): string {
    return documents === undefined ? name : `${name} (${formatCount(documents)})`;
}

/** What is said of a result under its title. */
export function detailsLine(result: Result): string {
    return [
        result.type_name,
        result.folder,
        result.document_date && formatDay(result.document_date),
        result.reference,
        result.amount && result.currency && formatAmount(result.amount, result.currency),
    ].filter(Boolean).join(' · ');
}

const STATE_WORDS = { draft: 'Draft', superseded: 'Superseded', withdrawn: 'Withdrawn' };

/** Where the words of a snippet are; the Official Version is the one meant when none is named. */
export function placeOf({ state, version, page }: Pick<Snippet, 'state' | 'version' | 'page'>): string {
    return state === 'official' ? `Page ${page}` : `${STATE_WORDS[state]}, Version ${version}, page ${page}`;
}

/** A Document suggested while someone types (src/search.rs, W14.8). */
export type Suggestion = { id: string; title: string; type_name: string; folder: string };

/** Which of `count` suggestions an arrow key goes to from `active`; -1 is the box itself, between the last and the first. */
export function stepped(active: number, count: number, key: 'ArrowDown' | 'ArrowUp'): number {
    const places = count + 1;
    return (active + 1 + (key === 'ArrowDown' ? 1 : places - 1)) % places - 1;
}

/** Said to a screen reader when the list opens or changes. */
export function suggestedLine(count: number): string {
    if (count === 0) return '';
    return count === 1 ? '1 Document suggested. Press the down arrow to choose it.' : `${count} Documents suggested. Press the down arrow to choose one.`;
}
