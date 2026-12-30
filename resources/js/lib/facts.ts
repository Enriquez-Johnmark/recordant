// Facts (src/facts.rs, W14.12, D-222): what a Document says of a Contact or a
// Project, and on which days.
import { formatAmount, formatDate, formatDay } from './format.ts';
import type { DocumentLink, LinkTo } from './links.ts';

export type FactKind = 'text' | 'date' | 'amount' | 'number';

/** A page that says it, of a Version the reader can open. */
export type FactSource = { document: string; title: string; number: number; page: number; official: boolean };

export type Fact = {
    id: string;
    about: { to: LinkTo; id: string; name: string; deleted: boolean };
    name: string;
    kind: FactKind;
    /** An amount or a number as text, exact. */
    value: string;
    currency?: string;
    unit?: string | null;
    /** The first and the last day it is true, as far as anyone knows. */
    from: string | null;
    until: string | null;
    sources: FactSource[];
    /** One of those pages is of an Official Version still. */
    stands: boolean;
    recorded_by: string;
    recorded_at: string;
    held_until: string | null;
    closed_as: 'ended' | 'succeeded' | 'corrected' | 'retracted' | null;
    can_change: boolean;
};

/** What a Document's type usually says (W14.13, D-224). */
export type UsualFact = { name: string; kind: FactKind; unit: string | null; /** Several can be true at once. */ several: boolean };

/** One on the list of the Document types page. */
export type ListedFact = UsualFact & { id: string };

/** The Facts a Document says; `source` is its Official Version, from Contribute, and `usual` what its type usually says. */
export type DocumentFacts = { facts: Fact[]; source: { number: number; pages: number | null } | null; usual: UsualFact[] };

/** The Facts of one name about a Contact or a Project. */
export type NamedFacts = { name: string; then: Fact[]; others: Fact[] };

export type Earlier = 'changed' | 'wrong' | 'beside';

/** A Fact as its form holds it. */
export type TypedFact = {
    to: LinkTo;
    /** What was typed, when it is none on the list. */
    id: string;
    name: string;
    kind: FactKind;
    value: string;
    currency: string;
    unit: string;
    from: string;
    until: string;
    page: string;
    /** What became of an earlier value, once the person was told of one. */
    earlier: Earlier | '';
    /** The one of what AI proposes that it is (W14.15). */
    proposal?: string;
};

export const KINDS: { value: FactKind; label: string }[] = [
    { value: 'text', label: 'Text' },
    { value: 'amount', label: 'Amount' },
    { value: 'date', label: 'Date' },
    { value: 'number', label: 'Number' },
];

export const EARLIER: { value: Earlier; label: string; hint: string }[] = [
    { value: 'changed', label: 'It changed', hint: 'The earlier one ends the day before the new one begins.' },
    { value: 'wrong', label: 'The earlier one was wrong', hint: 'The new one takes its place.' },
    { value: 'beside', label: 'Both are true', hint: 'Such as two owners at once.' },
];

const NOTHING: TypedFact = { to: 'contact', id: '', name: '', kind: 'text', value: '', currency: 'PHP', unit: '', from: '', until: '', page: '1', earlier: '' };

/** What a new one is about when the Document is linked to one thing alone. */
export function onlyLink(links: readonly DocumentLink[]): { to: LinkTo; id: string; name: string } | null {
    const about = new Map(links.filter((link) => link.deleted_at === null).map((link) => [link.record_id, link]));
    const [one] = about.values();
    return about.size === 1 && one ? { to: one.to, id: one.record_id, name: one.name } : null;
}

export function newFact(about: { to: LinkTo; id: string } | null): TypedFact {
    return { ...NOTHING, to: about?.to ?? 'contact', id: about?.id ?? '' };
}

/** What the type usually says and nobody recorded from this Document yet. */
export function notRecorded({ usual, facts }: Pick<DocumentFacts, 'usual' | 'facts'>): UsualFact[] {
    const recorded = new Set(facts.map(({ name }) => name.toLowerCase()));
    return usual.filter(({ name }) => !recorded.has(name.toLowerCase()));
}

/** What the form takes over from one the type usually says. */
export function asUsual({ name, kind, unit }: UsualFact): Pick<TypedFact, 'name' | 'kind' | 'unit' | 'value'> {
    return { name, kind, unit: unit ?? '', value: '' };
}

/** "Number, in sq m · several at once". */
export function usualLine({ kind, unit, several }: UsualFact): string {
    const what = KINDS.find(({ value }) => value === kind)?.label ?? kind;
    return [unit ? `${what}, in ${unit}` : what, several && 'several at once'].filter(Boolean).join(' · ');
}

/** The form for correcting `fact`, which `document` says. */
export function typedOf(fact: Fact, document: string): TypedFact {
    // Its newest page here: an older Version may say it on another.
    const page = fact.sources.find((source) => source.document === document)?.page ?? 1;
    return {
        to: fact.about.to, id: fact.about.id, name: fact.name, kind: fact.kind, value: fact.value,
        currency: fact.currency ?? 'PHP', unit: fact.unit ?? '', from: fact.from ?? '', until: fact.until ?? '', page: `${page}`, earlier: '',
    };
}

/** "PHP 55,000.00", "Jun 1, 2025" or "1,250.5 sq m". */
export function valueLine({ kind, value, currency, unit }: Pick<Fact, 'kind' | 'value' | 'currency' | 'unit'>): string {
    if (kind === 'amount') return formatAmount(value, currency ?? 'PHP');
    if (kind === 'date') return formatDay(value);
    if (kind === 'text') return value;
    // As text: a floating-point number would round a long one.
    const [whole = '', places] = value.split('.');
    const number = `${whole.replace(/\B(?=(\d{3})+$)/g, ',')}${places ? `.${places}` : ''}`;
    return unit ? `${number} ${unit}` : number;
}

/** Which days it is true, or null when no day is recorded. */
export function periodLine({ from, until }: Pick<Fact, 'from' | 'until'>): string | null {
    if (from && until) return from === until ? `On ${formatDay(from)}` : `${formatDay(from)} to ${formatDay(until)}`;
    if (from) return `From ${formatDay(from)}`;
    return until ? `Until ${formatDay(until)}` : null;
}

const CLOSED = { ended: 'A last day was recorded', succeeded: 'Another value followed', corrected: 'Corrected', retracted: 'Taken back' } as const;

/** Why it is held no more, and since when, or null when it still is. */
export function closedLine({ closed_as, held_until }: Pick<Fact, 'closed_as' | 'held_until'>): string | null {
    return closed_as && held_until ? `${CLOSED[closed_as]} on ${formatDate(held_until)}` : null;
}

/** "Page 3 of v2". */
export const pageLine = ({ page, number }: Pick<FactSource, 'page' | 'number'>) => `Page ${page} of v${number}`;

/** Where the Facts of a Contact or a Project are. */
export function factsUrl({ to, id }: { to: LinkTo; id: string }): string {
    return `/${to === 'contact' ? 'contacts' : 'projects'}/${id}/facts`;
}
