// What the Connections page says (W15.1, D-240): the other software that works
// in the company, each with a key of its own.
import { formatDate, formatTime } from './format.ts';

export type Connection = {
    id: string;
    name: string;
    /** Who made it, in whose name it works. */
    by: string | null;
    own: boolean;
    /** With commas between. */
    scopes: string;
    key_end: string;
    made_at: string;
    expires_at: string;
    last_used_at: string | null;
    /** `idle` while its maker may not connect software or works here no more. */
    state: 'works' | 'idle' | 'expired' | 'ended';
    ended_at: string | null;
    ended_by: string | null;
    /** Where its software is told of what happens (W15.2), and of what. */
    told_at: string | null;
    /** With commas between. */
    told_of: string | null;
    /** What came back the last time: a status of HTTP, or 0 for no answer. */
    answered: number | null;
    answered_at: string | null;
    failing_since: string | null;
    told_no_more_at: string | null;
};

export const STATES: Record<Connection['state'], { label: string; tone: 'ok' | 'warn' | 'neutral' }> = {
    works: { label: 'Works', tone: 'ok' },
    idle: { label: 'Stopped', tone: 'warn' },
    expired: { label: 'Expired', tone: 'neutral' },
    ended: { label: 'Ended', tone: 'neutral' },
};

/** What a connection can be allowed, in the order of the form. */
export const SCOPES = [
    { name: 'read', label: 'Read', short: 'read', hint: 'Folders, Documents, Contacts and Projects, but no files.' },
    { name: 'download', label: 'Download files', short: 'download files', hint: 'The Original files of Documents.' },
    { name: 'write', label: 'Add and change records', short: 'add and change records', hint: 'Contacts, Projects and what Documents are linked to.' },
    { name: 'send', label: 'Send files', short: 'send files', hint: 'To the Inbox, as a new Version, or filed for a Contact or Project.' },
] as const;

export const lasting = (days: number) => (days === 365 ? '1 year' : `${days} days`);

/** "Can read, download files and send files." */
export function canDo(scopes: string): string {
    const has = scopes.split(',');
    const can = SCOPES.filter((scope) => has.includes(scope.name)).map((scope) => scope.short);
    return `Can ${can.length > 1 ? `${can.slice(0, -1).join(', ')} and ${can.at(-1)}` : can.join('')}.`;
}

/** Whether it can be ended: whether anyone could still use its key. */
export const canEnd = (one: Connection) => one.state === 'works' || one.state === 'idle';

/** Who made it and when, and how long its key works. */
export function madeLine(one: Connection): string {
    const by = one.own ? 'you' : (one.by ?? 'someone who left');
    const until = one.state === 'expired' ? `Its key stopped working on ${formatDate(one.expires_at)}.` : `Its key works until ${formatDate(one.expires_at)}.`;
    return `Made by ${by} on ${formatDate(one.made_at)}. ${one.state === 'ended' ? endedLine(one) : until}`;
}

const endedLine = (one: Connection) => `Ended on ${formatDate(one.ended_at ?? one.expires_at)}${one.ended_by ? ` by ${one.ended_by}` : ''}.`;

export const usedLine = (one: Connection) => (one.last_used_at ? `Last used ${formatTime(one.last_used_at)}.` : 'Never used.');
