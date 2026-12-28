// W2.3 (D-153): finding a Document type by its name or one of its aliases,
// as the filing panel's type picker does.
import type { DocumentType } from '@/types';

/** The currencies an amount field offers, PHP first (D-153). */
export const CURRENCIES = ['PHP', 'USD', 'EUR', 'JPY', 'SGD', 'HKD', 'CNY', 'AUD', 'GBP'] as const;

/**
 * The type whose name or alias is exactly `text`, whatever the capitals and
 * spaces at either end: "or" is Payment Receipt. A name wins over an alias.
 */
export function resolveType(types: DocumentType[], text: string): DocumentType | null {
    const q = text.trim().toLowerCase();
    if (q === '') {
        return null;
    }
    return (
        types.find((t) => t.name.toLowerCase() === q) ??
        types.find((t) => t.aliases.some((a) => a.toLowerCase() === q)) ??
        null
    );
}

/** What the picker's list shows beside a name: its aliases, if any. */
export function aliasLabel(type: DocumentType): string {
    return type.aliases.length > 0 ? `Also: ${type.aliases.join(', ')}` : '';
}

/** Each field kind in words, in the order the Add field form offers them. */
export const KINDS = [
    { value: 'text', label: 'Text' },
    { value: 'number', label: 'Number' },
    { value: 'amount', label: 'Amount' },
    { value: 'date', label: 'Date' },
    { value: 'choice', label: 'Choice' },
    { value: 'yes_no', label: 'Yes or no' },
] as const;

export function kindLabel(kind: string): string {
    return KINDS.find((k) => k.value === kind)?.label ?? kind;
}

/** Aliases typed as one line, "OR, Official Receipt": split on commas, trimmed, blanks left out. */
export function splitAliases(text: string): string[] {
    return text.split(',').map((a) => a.trim()).filter((a) => a !== '');
}

/** When the Documents of a type are reminded of, from its days before the expiry date, the longest first (W10.2). */
export function reminderLine(days: number[]): string | null {
    const before = days.filter((d) => d > 0);
    const listed = before.length > 1 ? `${before.slice(0, -1).join(', ')} and ${before.at(-1)}` : String(before[0]);
    const parts = [
        before.length > 0 && `${listed} ${listed === '1' ? 'day' : 'days'} before`,
        days.includes(0) && 'on the day',
    ].filter((part) => typeof part === 'string');
    return parts.length > 0 ? `Reminds ${parts.join(' and ')} a Document expires.` : null;
}

/** A choice's options typed one per line, trimmed, blanks left out. */
export function splitOptions(text: string): string[] {
    return text.split('\n').map((o) => o.trim()).filter((o) => o !== '');
}

/** The ids of `ids` with the one at `index` moved by `step` (-1 up, 1 down); unchanged at either end. */
export function moved<T>(ids: T[], index: number, step: -1 | 1): T[] {
    const to = index + step;
    if (index < 0 || to < 0 || to >= ids.length) {
        return ids;
    }
    const next = [...ids];
    [next[index], next[to]] = [next[to] as T, next[index] as T];
    return next;
}

/** A step of a type's approval (W10.1, D-233); `who`: `role:<id>` or `person:<id>`, `gone`: that person does not work here any more. */
export type ApprovalStep = { who: string; name: string; gone: boolean };

type Approver = { who: string; name: string; /** Of a person whose name someone else has too. */ email: string | null };

/** What a step can name. */
export type Approvers = { roles: Approver[]; people: Approver[] };

/** The server refuses more. */
export const MOST_STEPS = 5;

/** What a step names, beside its name. */
export function stepKind(who: string): string {
    return who.startsWith('role:') ? 'Anyone with this role' : 'This person';
}
