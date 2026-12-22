// A Folder's list of Documents (W2.13, D-158). Its filters, order and page
// live in the page's address, under the names the server reads
// (src/document_list.rs), so a list can be kept, shared and gone back to.
// The server answers with what it really applied; every link here starts
// from that.
import type { Sensitivity, TypeField } from '@/types';
import { formatAmount, formatCount, formatDay } from './format.ts';
import type { QuickFilter } from './saved-filters.ts';
import { sensitivityLabel } from './sensitivity.ts';

export type SortKey = 'title' | 'reference' | 'document_date' | 'expiry_date' | 'event_date' | 'amount';

/** One Document in the list. */
export type Listed = {
    id: string;
    title: string;
    type_id: string;
    type_name: string;
    reference: string | null;
    document_date: string | null;
    /** An exact decimal with two places, as text. */
    amount: string | null;
    currency: string | null;
    expiry_date: string | null;
    event_date: string | null;
    sensitivity: Sensitivity | null;
    paper_original: 'kept' | 'none' | null;
    expired: boolean;
    official: boolean;
    /** A newer Draft; always null for someone with View. */
    waiting_draft: number | null;
};

/** The filters, order and page, as the address names them. */
export type Asked = {
    type: string | null;
    dated_from: string | null;
    dated_to: string | null;
    expires_from: string | null;
    expires_to: string | null;
    event_from: string | null;
    event_to: string | null;
    reference: string | null;
    currency: string | null;
    amount_from: string | null;
    amount_to: string | null;
    sensitivity: string | null;
    paper: string | null;
    expired: string | null;
    /** In how many days from today at most it expires (W2.12, D-160). */
    expires_within: number | null;
    /** Whether it has an Official Version. */
    official: string | null;
    field: string | null;
    value: string | null;
    /** Instead of `value`, for a number, an amount or a date (W9.7). */
    value_from: string | null;
    value_to: string | null;
    value_currency: string | null;
    sort: SortKey | null;
    direction: 'asc' | 'desc' | null;
    page: number;
};

export type AskedKey = Exclude<keyof Asked, 'page' | 'sort' | 'direction'>;

export type TypeChoice = { id: string; name: string; retired: boolean };

export type Order = { by: SortKey; descending: boolean };

export type DocumentsPanel = {
    documents: Listed[];
    total: number;
    page: number;
    per_page: number;
    asked: Asked;
    order: Order;
    types: TypeChoice[];
    /** The chosen type's fields. */
    fields: TypeField[];
    /** How many Documents the Folder holds, whatever the filters. */
    all: number;
    /** The saved filters, the built-in ones first (W2.12, D-160). */
    quick: QuickFilter[];
};

/** Every filter, in the order the address and the form have them. */
export const FILTERS = [
    'type', 'dated_from', 'dated_to', 'expires_from', 'expires_to', 'event_from', 'event_to', 'reference',
    'currency', 'amount_from', 'amount_to', 'sensitivity', 'paper', 'expired',
    'expires_within', 'official', 'field', 'value', 'value_from', 'value_to', 'value_currency',
] as const satisfies readonly AskedKey[];

/** The filters as a form holds them: '' is none. */
export type FilterForm = Record<AskedKey, string>;

export function filterForm(asked: Asked, fields: TypeField[]): FilterForm {
    const form = Object.fromEntries(FILTERS.map((key) => [key, String(asked[key] ?? '')])) as FilterForm;
    // An older address or saved filter asks for one number or day: the same from and to.
    return form.value !== '' && hasRange(fields.find((field) => field.id === asked.field))
        ? { ...form, value: '', value_from: form.value, value_to: form.value }
        : form;
}

/** Whether a field has values to look between (W9.7, D-183). */
export function hasRange(field: TypeField | undefined): boolean {
    return field !== undefined && ['number', 'amount', 'date'].includes(field.kind);
}

/** What taking a field's filter away clears. */
export const FIELD_KEYS = ['field', 'value', 'value_from', 'value_to', 'value_currency'] as const satisfies readonly AskedKey[];

/** The address of `folder`'s list; what is blank, and the first page, are left out. */
export function listUrl(folder: string, asked: Partial<Record<keyof Asked, string | number | null>>): string {
    const query = new URLSearchParams({ folder });
    for (const key of [...FILTERS, 'sort', 'direction', 'page'] as const) {
        const value = asked[key];
        if (value !== undefined && value !== null && value !== '' && !(key === 'page' && value === 1)) {
            query.set(key, String(value).trim());
        }
    }
    return `/folders?${query}`;
}

/** What a list asks for, as an address holds it, without its Folder and its page: what a saved filter keeps. */
export function askedQuery(asked: Asked): string {
    const query = new URLSearchParams(listUrl('', { ...asked, page: null }).split('?')[1]);
    query.delete('folder');
    return query.toString();
}

/** The orders the "Sort by" menu offers; the first is the one a list starts in. */
export const ORDERS = [
    { value: 'document_date desc', label: 'Newest document date' },
    { value: 'document_date asc', label: 'Oldest document date' },
    { value: 'title asc', label: 'Title, A to Z' },
    { value: 'title desc', label: 'Title, Z to A' },
    { value: 'amount desc', label: 'Largest amount' },
    { value: 'amount asc', label: 'Smallest amount' },
    { value: 'reference asc', label: 'Reference, A to Z' },
    { value: 'reference desc', label: 'Reference, Z to A' },
    { value: 'expiry_date asc', label: 'Earliest expiry date' },
    { value: 'expiry_date desc', label: 'Latest expiry date' },
    { value: 'event_date desc', label: 'Newest event date' },
    { value: 'event_date asc', label: 'Oldest event date' },
] as const satisfies readonly { value: `${SortKey} ${'asc' | 'desc'}`; label: string }[];

export function orderValue(order: Order): string {
    return `${order.by} ${order.descending ? 'desc' : 'asc'}`;
}

/** What an order adds to the address; the one a list starts in adds nothing. */
export function askedOrder(value: string): { sort: string | null; direction: string | null } {
    const [sort, direction] = value.split(' ');
    return value === ORDERS[0].value || !sort || !direction ? { sort: null, direction: null } : { sort, direction };
}

/** The order after pressing a column's header: that column, or the other way round when it leads already. */
export function headerOrder(now: Order, by: 'title' | 'document_date' | 'amount'): string {
    if (now.by === by) return `${by} ${now.descending ? 'asc' : 'desc'}`;
    return by === 'title' ? 'title asc' : `${by} desc`;
}

/** Where a Document stands: its Official Version, and a newer Draft for those who may know. */
export function standing(row: Pick<Listed, 'official' | 'waiting_draft'>): { label: string; draft: string | null } {
    return {
        label: row.official ? 'Official' : 'No Official version',
        draft: row.waiting_draft === null ? null : `v${row.waiting_draft} is a Draft`,
    };
}

/** What a paper original filter and detail say. */
export const PAPER = { kept: 'We keep it', none: 'We don’t have one', unset: 'Not recorded' } as const;

const isPaper = (value: string): value is keyof typeof PAPER => Object.hasOwn(PAPER, value);

function range(name: string, from: string | null, to: string | null): string {
    if (from !== null && to !== null) return from === to ? `${name}: ${from}` : `${name}: ${from} to ${to}`;
    return from === null ? `${name}: up to ${to}` : `${name}: from ${from}`;
}

/** A filter in use, in words, with the parts of the address that taking it away clears. */
export type ActiveFilter = { label: string; clears: AskedKey[] };

export function activeFilters({ asked, types, fields }: Pick<DocumentsPanel, 'asked' | 'types' | 'fields'>): ActiveFilter[] {
    const active: ActiveFilter[] = [];
    const add = (label: string, ...clears: AskedKey[]) => active.push({ label, clears });
    if (asked.type !== null) {
        // A field belongs to its type, so it goes with it.
        add(`Type: ${types.find((type) => type.id === asked.type)?.name ?? 'chosen'}`, 'type', ...FIELD_KEYS);
    }
    const field = fields.find((each) => each.id === asked.field);
    if (field) {
        const shown = (value: string | null) => value && (
            field.kind === 'amount' ? formatAmount(value.replaceAll(',', ''), asked.value_currency ?? 'PHP')
            : field.kind === 'date' ? shownDay(value)
            : field.kind === 'yes_no' ? (value === 'yes' ? 'Yes' : 'No')
            : value);
        add(asked.value === null ? range(field.label, shown(asked.value_from), shown(asked.value_to)) : `${field.label}: ${shown(asked.value)}`, ...FIELD_KEYS);
    }
    const dates = [
        ['Document date', 'dated_from', 'dated_to'],
        ['Expiry date', 'expires_from', 'expires_to'],
        ['Event date', 'event_from', 'event_to'],
    ] as const;
    for (const [name, from, to] of dates) {
        if (asked[from] !== null || asked[to] !== null) {
            add(range(name, asked[from] && formatDay(asked[from]), asked[to] && formatDay(asked[to])), from, to);
        }
    }
    if (asked.expired !== null) add(asked.expired === 'yes' ? 'Expired' : 'Not expired', 'expired');
    if (asked.expires_within !== null) add(asked.expires_within === 1 ? 'Expires today or tomorrow' : `Expires in the next ${asked.expires_within} days`, 'expires_within');
    if (asked.reference !== null) add(`Reference has “${asked.reference}”`, 'reference');
    if (asked.currency !== null) {
        const { currency } = asked;
        const shown = (amount: string | null) => amount && formatAmount(amount, currency);
        const from = shown(asked.amount_from);
        const to = shown(asked.amount_to);
        add(from === null && to === null ? `Amount in ${currency}` : range('Amount', from, to), 'currency', 'amount_from', 'amount_to');
    }
    if (asked.sensitivity !== null) {
        add(`Sensitivity: ${asked.sensitivity === 'unset' ? 'Not recorded' : sensitivityLabel(asked.sensitivity as Sensitivity)}`, 'sensitivity');
    }
    if (asked.paper !== null && isPaper(asked.paper)) add(`Paper original: ${PAPER[asked.paper]}`, 'paper');
    if (asked.official !== null) add(asked.official === 'yes' ? 'Has an Official version' : 'No Official version', 'official');
    return active;
}

/** A day the person typed into the address may not be one. */
function shownDay(day: string): string {
    return /^\d{4}-\d{2}-\d{2}$/.test(day) ? formatDay(day) : day;
}

/** The filters "More filters" hides, so it can open when one of them is in use. */
export function hiddenInUse(asked: Asked): boolean {
    return FILTERS.some((key) => key !== 'type' && key !== 'dated_from' && key !== 'dated_to' && asked[key] !== null);
}

/** The furthest ahead "Expires in the next" looks, as the server has it. */
const MOST_DAYS = 3650;

const NUMBER = /^-?[\d,]*\d[\d,]*(\.\d+)?$/;

/** What is wrong with the numbers typed, by field; the server drops what it cannot read. */
export function filterProblems(form: FilterForm, fields: TypeField[]): Partial<Record<AskedKey, string>> {
    const problems: Partial<Record<AskedKey, string>> = {};
    const check = (key: AskedKey, places: number) => {
        const value = form[key].trim();
        if (value === '') return;
        const decimals = value.split('.')[1]?.length ?? 0;
        if (!NUMBER.test(value) || decimals > places) {
            problems[key] = places === 2 ? 'Enter an amount, such as 1,234.50.' : 'Enter a number, such as 1,234.50.';
        }
    };
    check('amount_from', 2);
    check('amount_to', 2);
    const days = form.expires_within.trim();
    if (days !== '' && !(/^\d{1,4}$/.test(days) && Number(days) >= 1 && Number(days) <= MOST_DAYS)) {
        problems.expires_within = `Enter a number of days from 1 to ${formatCount(MOST_DAYS)}.`;
    }
    const field = fields.find((each) => each.id === form.field);
    if (field?.kind === 'amount' || field?.kind === 'number') {
        const places = field.kind === 'amount' ? 2 : 6;
        check('value_from', places);
        check('value_to', places);
    }
    return problems;
}

/** How many Documents the list holds, in words. */
export function totalLine(total: number, filtered: boolean): string {
    const documents = total === 1 ? '1 Document' : `${formatCount(total)} Documents`;
    if (!filtered) return documents;
    return total === 1 ? `${documents} matches` : `${documents} match`;
}

/** "51 to 60 of 60", and how many pages there are. */
export function paging({ total, page, per_page, documents }: Pick<DocumentsPanel, 'total' | 'page' | 'per_page' | 'documents'>) {
    const first = (page - 1) * per_page + 1;
    return {
        pages: Math.max(1, Math.ceil(total / per_page)),
        line: `${first} to ${first + documents.length - 1} of ${formatCount(total)}`,
    };
}
