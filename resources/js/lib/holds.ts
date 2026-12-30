// What the Legal holds page and a Document's page say (W11.2, D-235).
import { formatCount, formatDate } from './format.ts';

export type HeldThing = 'document' | 'folder' | 'contact' | 'project';
export type HeldItem = {
    what: HeldThing;
    id: string;
    /** None for a Document or Folder the reader can't open. */
    name: string | null;
};
export type NamedHold = { id: string; name: string };
export type Hold = NamedHold & {
    reason: string;
    /** None once they have left. */
    placed_by: string | null;
    placed_at: string;
    released: { by: string | null; at: string; reason: string } | null;
    items: HeldItem[];
    /** How many of the Documents on it the reader can open. */
    documents: number;
};
/** On a Document's page, for an admin. */
export type DocumentHolds = { on: NamedHold[]; others: NamedHold[] };
export type ChosenThing = { what: HeldThing; id: string };

/** Always the same words, whether or not there is something the reader can't open. */
export const REACHES = 'A hold also reaches Folders inside that have their own list of people, and linked Documents, that you may not be able to open. What is filed or linked there later is on hold too, and stays so until the hold is released.';

/** "The Folder Contracts, with everything in it" */
export function itemLine({ what, name }: HeldItem, project: string): string {
    switch (what) {
        case 'document':
            return name ?? 'A Document you can’t open now';
        case 'folder':
            return name === null ? 'A Folder you can’t open, with everything in it' : `${name}, with everything in it`;
        case 'contact':
            return `Every Document linked to ${name ?? 'one Contact'}`;
        default:
            return `Every Document linked to ${name ?? `one ${project}`}`;
    }
}

const by = (name: string | null) => name ?? 'someone who has left';

/** "Placed by Maria Santos on Dec 28, 2026. You can open 12 of the Documents on it." */
export function holdLine(hold: Hold): string {
    const placed = `Placed by ${by(hold.placed_by)} on ${formatDate(hold.placed_at)}.`;
    if (hold.released) return `${placed} Released by ${by(hold.released.by)} on ${formatDate(hold.released.at)}.`;
    const count = hold.documents === 0 ? 'none' : formatCount(hold.documents);
    return `${placed} You can open ${count} of the Documents on it now.`;
}

/** "“Cruz case” and “BIR audit 2026”" */
export function holdNames(holds: readonly NamedHold[]): string {
    const names = holds.map((hold) => `“${hold.name}”`);
    const last = names.pop() ?? '';
    return names.length > 0 ? `${names.join(', ')} and ${last}` : last;
}
