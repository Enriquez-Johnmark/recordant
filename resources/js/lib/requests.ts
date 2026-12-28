// Document requests and checklists (W10.3, D-231): what the server sends, and
// what the screens say of it.
import type { Person } from './comments.ts';
import { type Who, whoName } from './document-page.ts';
import { formatDay, formatTime } from './format.ts';

export type OpenRequest = {
    id: string;
    type_id: string;
    type_name: string;
    /** What it should be, in words. */
    needed: string | null;
    of: Who;
    by: Who;
    due_on: string | null;
    overdue: boolean;
    can_cancel: boolean;
};

export type Requests = { open: OpenRequest[]; people: Person[] };

export type Required = {
    id: string;
    name: string;
    retired: boolean;
    /** For the reader alone: only Documents they can open count. */
    standing: 'there' | 'expired' | 'missing';
};

export type RecordChecklist = {
    chosen: string | null;
    name: string | null;
    types: Required[];
    /** The ones it can have; none for someone who may not change it. */
    offered: { id: string; name: string }[];
};

export type MyRequest = {
    id: string;
    to: 'contact' | 'project';
    record: string;
    name: string;
    type_name: string | null;
    needed: string | null;
    of: Who;
    by: Who;
    asked_at: string;
    ended_at: string | null;
    ended_by: Who | null;
    due_on: string | null;
    overdue: boolean;
    state: 'open' | 'filled' | 'cancelled';
    document: { id: string; title: string } | null;
};

export type Checklist = {
    id: string;
    name: string;
    is_for: 'contact' | 'project';
    types: { id: string; name: string; retired: boolean }[];
};

/** What is asked for, in one line. */
export function wanted({ needed, type_name }: { needed: string | null; type_name: string | null }): string {
    return needed ?? type_name ?? 'A Document';
}

/** Who asked whom and by when, under what is asked for on a Contact's page. */
export function askedLine({ needed, type_name, of, by, due_on }: OpenRequest): string {
    return [needed && type_name, `Asked of ${whoName(of)} by ${whoName(by)}`, due_on && `Needed by ${formatDay(due_on)}`].filter(Boolean).join(' · ');
}

/** The same on the Requests page, where one of the two is the reader. */
export function myLine(request: MyRequest, list: 'to_do' | 'asked'): string {
    const { needed, type_name, of, by, due_on, state } = request;
    const who = list === 'to_do' ? `Asked by ${whoName(by)}` : `Asked of ${whoName(of)}`;
    return [needed && type_name, who, state === 'open' && due_on && `Needed by ${formatDay(due_on)}`].filter(Boolean).join(' · ');
}

/** How one ended, for whoever asked. */
export function endedLine({ state, ended_by, ended_at }: MyRequest): string | null {
    if (state === 'open' || !ended_by || !ended_at) return null;
    return `${state === 'filled' ? 'Filed' : 'Cancelled'} by ${whoName(ended_by)}, ${formatTime(ended_at)}`;
}

/** The page where a file for a request is attached. */
export function attachUrl({ id, to, record }: Pick<MyRequest, 'id' | 'to' | 'record'>): string {
    return `/${to}s/${record}?request=${id}`;
}

/** The request in the address of a Contact's or Project's page, when it is still open. */
export function answered(url: string, open: OpenRequest[]): OpenRequest | null {
    const asked = new URLSearchParams(url.split('?')[1] ?? '').get('request');
    return open.find(({ id }) => id === asked) ?? null;
}

/** "3 of 5 are there." */
export function progress(types: Required[]): string {
    const there = types.filter(({ standing }) => standing === 'there').length;
    return there === types.length ? 'Everything on it is there.' : `${there} of ${types.length} there.`;
}

export const STANDINGS = {
    there: { label: 'There', tone: 'ok' },
    expired: { label: 'Expired', tone: 'warn' },
    missing: { label: 'Missing', tone: 'neutral' },
} as const;
