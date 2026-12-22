// Saved filters of the Folder list (W2.12, D-160): which are buttons, and
// what the page says about each one.
import type { Asked } from './folder-list.ts';

/** One quick filter, as `src/saved_filters.rs` sends it. */
export type QuickFilter = {
    /** Null for a built-in one. */
    id: string | null;
    name: string;
    shared: boolean;
    /** Who shared it, when that is someone else who still works here. */
    shared_by: string | null;
    can_change: boolean;
    /** What it looks for, under the names of the page's address. */
    asked: Asked;
    active: boolean;
    /** Null for one that is not a button, or is out of date. */
    count: number | null;
    outdated: boolean;
};

export type SavedFilter = QuickFilter & { id: string };

export function isSaved(filter: QuickFilter): filter is SavedFilter {
    return filter.id !== null;
}

/** Those with a count are buttons; the open one is too, so it never hides under "More". */
export function isButton(filter: QuickFilter): boolean {
    return filter.count !== null || (filter.active && !filter.outdated);
}

/** Who sees a saved filter. */
export function audience(filter: SavedFilter): string {
    if (!filter.shared) return 'Only you can see it';
    return filter.shared_by === null ? 'Shared with everyone' : `Shared by ${filter.shared_by}`;
}
