// The Document page (W2.13, D-158): what the server sends of a Document at
// each level. Its Activity log entries come from the server in words.
import type { Capture } from './captures.ts';
import type { Sensitivity, Signature, TypeField, Unchecked } from '@/types';
import type { Level } from './folders.ts';
import { formatAmount, formatCount, formatDate, formatDay } from './format.ts';
import type { Preview } from './preview.ts';
import type { Unlock } from './unlocking.ts';

export type Amount = { amount: string; currency: string };

/** A type field's value as the Document keeps it (D-153). */
export type Stored = string | boolean | Amount | null;

export type DocumentDetails = {
    document: string;
    revision: number;
    can_edit: boolean;
    title: string;
    type_id: string;
    type_name: string;
    standard: {
        reference: string | null;
        document_date: string | null;
        amount: Amount | null;
        expiry_date: string | null;
        event_date: string | null;
        /** The day someone should look at it again (W10.2). */
        review_date: string | null;
        paper: { original: 'kept' | 'none' | null; location: string | null; keeper: string | null };
        sensitivity: Sensitivity | null;
    };
    expired: boolean;
    fields: (TypeField & { value: Stored })[];
};

/** Who did something; someone who has left is not named. */
export type Who = { kind: 'member' | 'outside'; name: string } | { kind: 'left' } | { kind: 'system' };

export type VersionLabels = { revision_label: string | null; issue_status: string | null };

export type Copy = 'none' | 'making' | 'ready' | 'failed';

/** The file of a Version as it was sent, which is never changed. */
/** `checked`: when it was last compared with what was stored, and whether it was the same (W5.3). `first_pages`: how many of its pages can be searched, when it is longer than we read (W4.3). `hard_pages`: where the reader was unsure, and `no_words`: it found none (W9.4). `copy`: how it stands with its searchable copy; null when it can have none (W9.5). `preview`: how far its pages are; null until its turn has come (W3.6). `unlock`: how it stands with the copy that opens without its password; null for a file that has none (W14.7). */
export type OriginalFile = { name: string; size: number; media_type: string; unchecked: Unchecked; virus: string | null; checked: { at: string; sound: boolean } | null; first_pages: number | null; hard_pages: number[]; no_words: boolean; copy: Copy | null; preview: Preview | null; unlock: Unlock | null };

/** What is said of a file with more pages than we read (W4.3, D-203). */
export function partlySearchable(pages: number): string {
    return `Search finds words on its first ${formatCount(pages)} pages only.`;
}

/** What is said of a file whose words we could not read well (W9.4, D-211); null when we could. */
export function hardToRead({ hard_pages: pages, no_words: none }: Pick<OriginalFile, 'hard_pages' | 'no_words'>): string | null {
    if (none) return 'We found no words in this file, so search finds it only by its details.';
    const [first, ...others] = pages.map(formatCount);
    if (first === undefined) return null;
    const last = others.pop();
    if (last === undefined) return `Search misses words on page ${first}.`;
    // A long list says less than how many there are.
    if (others.length > 3) return `Search misses words on ${formatCount(pages.length)} of its pages, the first of them page ${first}.`;
    return `Search misses words on pages ${[first, ...others].join(', ')} and ${last}.`;
}

/** How the approval of a Version stands (W10.1, D-233): the last one asked for. */
export type Approval = {
    state: 'open' | 'approved' | 'rejected' | 'cancelled';
    asked_by: Who;
    asked_at: string;
    ended_by: Who | null;
    ended_at: string | null;
    /** Why it was rejected. */
    reason: string | null;
    /** In order; `name`: the role or person who can take it, none for a role that was deleted. */
    steps: { name: string | null; by: Who | null; at: string | null }[];
    /** Nobody can take the step whose turn it is, as things are now. */
    stuck: boolean;
};

/** "Waiting for approval, asked for by Jose Cruz, Dec 28, 2026"; nothing of one that was only asked for and stopped. */
export function approvalLine({ state, asked_by, asked_at, ended_by, ended_at }: Approval): string | null {
    if (state === 'open') return `Waiting for approval, asked for by ${whoName(asked_by)}, ${formatDate(asked_at)}`;
    if (state === 'approved' && ended_at) return `Approved, ${formatDate(ended_at)}`;
    if (state === 'rejected' && ended_by && ended_at) return `Not approved: rejected by ${whoName(ended_by)}, ${formatDate(ended_at)}`;
    return null;
}

/** Each step in words: who took it, who can now, or whose turn comes later. */
export function approvalSteps({ state, steps, ended_by }: Approval): string[] {
    const turn = steps.findIndex((step) => !step.by);
    return steps.map(({ name, by, at }, index) => {
        const who = name ?? 'A role that was deleted';
        if (by && at) return `${who}: approved by ${whoName(by)}, ${formatDate(at)}`;
        if (state === 'rejected' && ended_by && index === turn) return `${who}: rejected by ${whoName(ended_by)}`;
        if (state !== 'open') return `${who}: did not decide`;
        return index === turn ? `${who}: their turn` : `${who}: after that`;
    });
}

export type VersionState = 'draft' | 'official' | 'superseded' | 'withdrawn';

export type VersionRow = {
    id: string;
    file: OriginalFile;
    number: number;
    state: VersionState;
    labels: VersionLabels;
    added_at: string;
    added_by: Who;
    /** How it arrived (W3.7); none for one that came before that was kept. */
    capture: Capture | null;
    /** Which pages of a scan it is, as `1-4`, when it was split off one (W14.4). */
    of_scan: string | null;
    based_on: number | null;
    /** A Draft added when another Version, or none, was Official (W9.2). */
    out_of_date: boolean;
    /** The first Version before it that is the same file (W3.8). */
    same_as: number | null;
    reason: string | null;
    marked: { by: Who; at: string; note: string | null } | null;
    signature: Signature;
    /** It is Official without the approval its type asks for (W10.1). */
    unapproved: boolean;
    approval: Approval | null;
    /** What the person may do to it; the server checks each again. */
    can: { mark: boolean; /** Marking it takes a reason, as it is not approved. */ mark_unapproved: boolean; ask: boolean; cancel: boolean; approve: boolean; withdraw: boolean; label: boolean; trash: boolean; read_again: boolean; evidence: boolean };
};

/** With View, the Official Version alone; from Contribute, all of them. */
export type Versions = { official: OfficialVersion | null } | { all: VersionRow[] };

export type OfficialVersion = { file: OriginalFile; number: number; labels: VersionLabels; added_at: string; signature: Signature; unapproved: boolean };

/** The person's own file, being checked or refused lately. One attached to a Contact or Project (W6.4) that could not be filed there waits in the `inbox`. */
export type Arriving = { id: string; filename: string; status: 'quarantined' | 'held' | 'rejected' | 'inbox' | 'same_file'; reject_reason: string | null; slow: boolean };

/** The files that were being checked and are now where they were sent: a refused one stays on the list. */
export function arrived(before: Arriving[], now: Arriving[]): string[] {
    return before.filter((upload) => upload.status === 'quarantined' && !now.some(({ id }) => id === upload.id)).map((upload) => upload.filename);
}

/** One value that changed; null is nothing recorded. */
export type Changed = { label: string; from: string | null; to: string | null };

/** An entry of the Activity log in words (src/activity_words.rs): what was done, after who did it, then what goes with it. */
export type Told = { who: string | null; did: string; notes: string[]; changes: Changed[] };

export type DocumentEntry = Told & { id: string; at: string };

export type ActivityPanel = { entries: DocumentEntry[]; more: number | null };

export type InFolder = { id: string; path: string; level: Level };

export function whoName(who: Who): string {
    if (who.kind === 'member') return who.name;
    if (who.kind === 'outside') return `${who.name} (outside the company)`;
    return who.kind === 'left' ? 'Someone who has left' : 'Recordant';
}

export const STATES: Record<VersionState, { label: string; tone: 'ok' | 'warn' | 'neutral' }> = {
    draft: { label: 'Draft', tone: 'neutral' },
    official: { label: 'Official', tone: 'ok' },
    superseded: { label: 'Superseded', tone: 'neutral' },
    withdrawn: { label: 'Withdrawn', tone: 'warn' },
};

/** "v3 · Rev C · For Approval". */
export function versionName(number: number, labels: VersionLabels): string {
    return [`v${number}`, labels.revision_label, labels.issue_status].filter(Boolean).join(' · ');
}

/** What the page says of the paper original. */
export function paperLine(original: 'kept' | 'none' | null): string | null {
    if (original === null) return null;
    return original === 'kept' ? 'We keep it' : 'We don’t have one';
}

const day = /^\d{4}-\d{2}-\d{2}$/;

/** A stored value in words; null when there is none. */
export function valueText(value: unknown): string | null {
    if (value === null || value === undefined || value === '') return null;
    if (typeof value === 'boolean') return value ? 'Yes' : 'No';
    if (typeof value === 'string') return day.test(value) ? formatDay(value) : value;
    if (typeof value === 'number') return String(value);
    if (typeof value === 'object' && 'amount' in value && 'currency' in value) {
        return formatAmount(String(value.amount), String(value.currency));
    }
    return null;
}

/**
 * The Draft the page's main button marks Official (D-158): the newest one,
 * when it is newer than the Official, for someone who may mark it.
 */
export function waitingDraft(versions: VersionRow[]): VersionRow | null {
    const official = versions.find((version) => version.state === 'official')?.number ?? 0;
    const newest = versions.find((version) => version.state === 'draft');
    // One that lacks approval is not what the page asks for (W10.1).
    return newest && newest.number > official && newest.can.mark && !newest.can.mark_unapproved ? newest : null;
}

/** What a Version was based on, and for a Draft what is Official instead (W9.2, D-039). */
export function basedOn({ based_on, out_of_date }: Pick<VersionRow, 'based_on' | 'out_of_date'>, official: number | null): string | null {
    if (!out_of_date) return based_on === null ? null : `Based on v${based_on}`;
    if (based_on === null) return `Added before v${official} became Official`;
    return official === null ? `Based on v${based_on}, which is no longer Official` : `Based on v${based_on}, but v${official} is now Official`;
}

/** What marking a Version Official changes, before it is done. */
export function markingHint(version: Pick<VersionRow, 'number' | 'based_on' | 'out_of_date'>, official: number | null): string {
    const { number } = version;
    const changes = official === null
        ? `People with View will see v${number}.`
        : `v${official} becomes Superseded, and people with View will see v${number} instead.`;
    // With no Official now, there is nothing newer to have missed.
    return version.out_of_date && official !== null ? `${changes} ${basedOn(version, official)}, so check first that v${number} has everything v${official} changed.` : changes;
}

/** The type's fields as the edit form draws them. */
export function editable(fields: DocumentDetails['fields']): TypeField[] {
    return fields.map((field) => ({
        ...field,
        // A choice no longer offered may stay (D-156), so it stays on the list.
        options: typeof field.value === 'string' && field.kind === 'choice' && !field.options.includes(field.value) ? [...field.options, field.value] : field.options,
    }));
}

/** The values of the type's fields as the edit form starts with them. */
export function formValues(fields: DocumentDetails['fields']): { details: Record<string, string>; currencies: Record<string, string> } {
    const details: Record<string, string> = {};
    const currencies: Record<string, string> = {};
    for (const { id, value } of fields) {
        if (value === null) continue;
        if (typeof value === 'boolean') details[id] = value ? 'yes' : 'no';
        else if (typeof value === 'string') details[id] = value;
        else {
            details[id] = value.amount;
            currencies[id] = value.currency;
        }
    }
    return { details, currencies };
}
