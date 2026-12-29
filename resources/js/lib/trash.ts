// What the Trash page says (W2.10, D-155).
import { formatCount } from './format.ts';
import type { NamedHold } from './holds.ts';
import type { StillKept } from './retention.ts';
import type { Elsewhere } from './same-file.ts';

export type TrashedItem = {
    kind: 'document' | 'version';
    id: string;
    title: string;
    number: number | null;
    folder: string;
    by: string | null;
    at: string;
    can_delete: boolean;
    /** The legal holds that keep it; told to an admin alone (W11.2). */
    holds: NamedHold[];
    /** Its retention is not over; told to someone who may delete it (W11.1). */
    retention: StillKept | null;
    /** Where a copy stays, for someone who may delete it. */
    elsewhere: Elsewhere | null;
    /** The scan it was split off goes with it (W14.4). */
    scan_goes: boolean;
};

/** A whole Document by its title, a single Version as "v3 of Lease contract". */
export function itemName(item: Pick<TrashedItem, 'kind' | 'title' | 'number'>) {
    return item.kind === 'version' ? `v${item.number} of ${item.title}` : item.title;
}

/** What is said of a search in Trash. */
export function foundLine(found: number, sought: string) {
    return `${found === 1 ? '1 item' : `${formatCount(found)} items`} in Trash for “${sought.trim()}”`;
}

/** Where a trashed item is restored or deleted. */
export function itemUrl(item: Pick<TrashedItem, 'kind' | 'id'>) {
    return item.kind === 'version' ? `/trash/versions/${item.id}` : `/trash/documents/${item.id}`;
}

export type DeleteCategory = { value: 'clean_up' | 'disposal' | 'erasure'; label: string; hint: string };

// The first may be recovered for a time (W7.4 builds it); the others never
// are (D-082, D-098).
export const DELETE_CATEGORIES: DeleteCategory[] = [
    {
        value: 'clean_up',
        label: 'Clean-up or mistake',
        hint: 'It may be recoverable for up to 120 days. Ask Recordant support.',
    },
    {
        value: 'disposal',
        label: 'Disposal',
        hint: 'You no longer have to keep it. It can never be recovered.',
    },
    {
        value: 'erasure',
        label: 'Data-subject erasure',
        hint: 'A person asked you to erase their data. It can never be recovered, and what the Activity log says about it is blanked.',
    },
];
