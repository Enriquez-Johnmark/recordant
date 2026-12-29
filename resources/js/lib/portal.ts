// The client portal (W12.2, D-250): what the server sends, and what the
// screens say of it, for those outside and for whoever lets them in.
import type { Preview } from './preview.ts';
import { formatDate, formatDay } from './format.ts';
import type { Unchecked } from '../types.ts';

export type Host = { id: string; name: string; others: boolean };
export type Shelf = { id: string; path: string };

export type ToAnswer = { id: string; type_name: string | null; needed: string | null; by: string | null; due_on: string | null; overdue: boolean };

export type SentFile = { id: string; filename: string; sent_at: string; state: 'checking' | 'held' | 'received' | 'refused'; reason: string | null };

export type OutsideDocument = { id: string; title: string; type_name: string | null; document_date: string | null };

export type OutsideShown = OutsideDocument & {
    folder: Shelf;
    number: number;
    filename: string;
    media_type: string;
    size: number;
    unchecked: Unchecked;
    downloads: boolean;
    preview: Preview | null;
};

export type OutsidePerson = {
    id: string;
    name: string;
    email: string;
    state: 'invited' | 'expired' | 'active' | 'ended';
    invited_at: string;
    expires_at: string;
    joined_at: string | null;
    ended_at: string | null;
    folders: { id: string; name: string; downloads: boolean }[] | null;
};

export type Choice = { id: string; name: string; email: string };
/** Those outside on the Access tab of a Folder. */
export type OutsideAccess = { open_to: (Choice & { downloads: boolean; invited: boolean })[]; people: Choice[] };

/** How a file they sent stands. What became of it afterwards is not theirs to know. */
export const SENT: Record<SentFile['state'], { label: string; tone: 'ok' | 'warn' | 'neutral' }> = {
    checking: { label: 'Being checked', tone: 'neutral' },
    held: { label: 'Waiting for the company', tone: 'neutral' },
    received: { label: 'Received', tone: 'ok' },
    refused: { label: 'Not accepted', tone: 'warn' },
};

export const PEOPLE: Record<OutsidePerson['state'], { label: string; tone: 'ok' | 'warn' | 'neutral' }> = {
    invited: { label: 'Invited', tone: 'neutral' },
    expired: { label: 'Link expired', tone: 'warn' },
    active: { label: 'Has access', tone: 'ok' },
    ended: { label: 'Ended', tone: 'neutral' },
};

/** What is asked for, in one line. */
export function askedFor({ needed, type_name }: ToAnswer): string {
    return needed ?? type_name ?? 'A document';
}

/** "Mayor's Permit · Asked by Ana Reyes · Needed by Jan 15, 2027". */
export function askedBy({ needed, type_name, by, due_on }: ToAnswer): string {
    return [needed && type_name, by && `Asked by ${by}`, due_on && `Needed by ${formatDay(due_on)}`].filter(Boolean).join(' · ');
}

/** "Official Receipt · Dec 3, 2026". */
export function documentLine({ type_name, document_date }: OutsideDocument): string {
    return [type_name, document_date && formatDay(document_date)].filter(Boolean).join(' · ');
}

/** When something last happened with their access. */
export function personLine({ state, invited_at, expires_at, joined_at, ended_at }: OutsidePerson): string {
    if (state === 'ended' && ended_at) return `Ended ${formatDate(ended_at)}`;
    if (state === 'active' && joined_at) return `Joined ${formatDate(joined_at)}`;
    const sent = `Sent ${formatDate(invited_at)}`;
    return state === 'expired' ? `${sent} · Expired ${formatDate(expires_at)}` : `${sent} · Works until ${formatDate(expires_at)}`;
}
