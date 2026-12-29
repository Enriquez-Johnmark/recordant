// What a connection's software is told of (W15.2, D-241), in the words of the
// Connections page.
import type { Connection } from './connections.ts';
import { formatTime } from './format.ts';

/** What it can be told of, by what it is about, in the order of the form. */
export const EVENTS = [
    {
        about: 'Documents',
        events: [
            { name: 'document.filed', label: 'Filed' },
            { name: 'document.changed', label: 'Details or links changed' },
            { name: 'document.moved', label: 'Moved' },
            { name: 'document.trashed', label: 'Put in Trash' },
            { name: 'document.restored', label: 'Restored' },
            { name: 'document.deleted', label: 'Deleted for good' },
        ],
    },
    {
        about: 'Versions',
        events: [
            { name: 'version.added', label: 'Added' },
            { name: 'version.official', label: 'Marked Official' },
            { name: 'version.withdrawn', label: 'Withdrawn' },
        ],
    },
    {
        about: 'Contacts',
        events: [
            { name: 'contact.added', label: 'Added' },
            { name: 'contact.changed', label: 'Changed' },
            { name: 'contact.deleted', label: 'Deleted' },
            { name: 'contact.restored', label: 'Restored' },
        ],
    },
    {
        about: 'Projects',
        events: [
            { name: 'project.added', label: 'Added' },
            { name: 'project.changed', label: 'Changed' },
            { name: 'project.deleted', label: 'Deleted' },
            { name: 'project.restored', label: 'Restored' },
        ],
    },
] as const;

/** Whether its maker can choose what it is told of: it works, and can read. */
export const canBeTold = (one: Connection) => one.own && one.state === 'works' && one.scopes.split(',').includes('read');

/** Whether a new start is needed: nothing got through for too long. */
export const toldNoMore = (one: Connection) => one.told_no_more_at !== null;

/** Where it is told and of how much, or nothing when it is not. */
export function toldLine(one: Connection): string | null {
    if (!one.told_at || !one.told_of) return null;
    const many = one.told_of.split(',').length;
    return `Told of ${many === 1 ? '1 kind of change' : `${many} kinds of changes`} at ${one.told_at}`;
}

/** How it went the last time, or nothing before the first. */
export function answerLine(one: Connection): string | null {
    if (one.told_no_more_at) return `We stopped telling it on ${formatTime(one.told_no_more_at)}, because nothing got through. Save the address again to start again from then.`;
    if (!one.answered_at) return null;
    if (!one.failing_since) return `It last took a message ${formatTime(one.answered_at)}.`;
    const why = one.answered ? `it answered with error ${one.answered}` : 'it did not answer';
    return `Nothing got through since ${formatTime(one.failing_since)}: ${why}. We try again for two days.`;
}
