// The Document page (W2.13, D-158): what the server sends of a Document at
// each level, and its Activity log entries in plain sentences.
import type { Sensitivity, Signature, TypeField } from '@/types';
import type { Level } from './folders.ts';
import { formatAmount, formatDay } from './format.ts';
import { sensitivityLabel } from './sensitivity.ts';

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
        paper: { original: 'kept' | 'none' | null; location: string | null; keeper: string | null };
        sensitivity: Sensitivity | null;
    };
    expired: boolean;
    fields: (TypeField & { value: Stored })[];
};

/** Who did something; someone who has left is not named. */
export type Who = { kind: 'member'; name: string } | { kind: 'left' } | { kind: 'system' };

export type VersionLabels = { revision_label: string | null; issue_status: string | null };

export type VersionState = 'draft' | 'official' | 'superseded' | 'withdrawn';

export type VersionRow = {
    id: string;
    number: number;
    state: VersionState;
    labels: VersionLabels;
    added_at: string;
    added_by: Who;
    based_on: number | null;
    reason: string | null;
    marked: { by: Who; at: string; note: string | null } | null;
    signature: Signature;
    /** What the person may do to it; the server checks each again. */
    can: { mark: boolean; withdraw: boolean; label: boolean; trash: boolean };
};

/** With View, the Official Version alone; from Contribute, all of them. */
export type Versions = { official: OfficialVersion | null } | { all: VersionRow[] };

export type OfficialVersion = { number: number; labels: VersionLabels; added_at: string; signature: Signature };

/** The person's own new Version, being checked or refused lately. */
export type Arriving = { id: string; filename: string; status: 'quarantined' | 'rejected'; reject_reason: string | null };

/** The files that were being checked and are now Versions: a refused one stays on the list. */
export function arrived(before: Arriving[], now: Arriving[]): string[] {
    return before.filter((upload) => upload.status === 'quarantined' && !now.some(({ id }) => id === upload.id)).map((upload) => upload.filename);
}

export type DocumentEntry = {
    id: string;
    at: string;
    by: Who;
    action: string;
    number: number | null;
    ip: string | null;
    device: string | null;
    values: Record<string, unknown>;
};

export type ActivityPanel = { entries: DocumentEntry[]; more: number | null };

export type InFolder = { id: string; path: string; level: Level };

export function whoName(who: Who): string {
    if (who.kind === 'member') return who.name;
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

/** One value that changed; null is nothing recorded. */
export type Changed = { label: string; from: string | null; to: string | null };

/** An entry in words: what was done, after who did it, then what goes with it. */
export type Told = { who: string | null; did: string; notes: string[]; changes: Changed[] };

const NAMES: Record<string, string> = {
    title: 'Title',
    type: 'Type',
    reference: 'Reference',
    document_date: 'Document date',
    amount: 'Amount',
    expiry_date: 'Expiry date',
    event_date: 'Event date',
    paper_original: 'Paper original',
    paper_location: 'Where the paper is',
    paper_keeper: 'Who keeps the paper',
    sensitivity: 'Sensitivity label',
    revision_label: 'Revision label',
    issue_status: 'Issue status',
};

const record = (value: unknown): Record<string, unknown> => (typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {});
const text = (value: unknown): string | null => (typeof value === 'string' && value !== '' ? value : null);

/** "in Contracts"; nothing when there is no name. */
const place = (word: string, value: unknown): string => (text(value) === null ? '' : ` ${word} ${text(value)}`);

function shownAs(name: string, value: unknown): string | null {
    if (name === 'paper_original' && (value === 'kept' || value === 'none')) return paperLine(value);
    if (name === 'sensitivity' && typeof value === 'string') return sensitivityLabel(value as Sensitivity);
    // Typed text that looks like a day is still what was typed.
    if (name === 'title' || name === 'reference' || name.startsWith('paper_') || name.endsWith('_label') || name === 'issue_status') return text(value);
    return valueText(value);
}

/** What changed between two sets of values, the standard details first. */
export function changesOf(old: unknown, now: unknown, labels: unknown = {}): Changed[] {
    const [before, after, names] = [record(old), record(now), record(labels)];
    const changes: Changed[] = [];
    for (const [name, label] of Object.entries(NAMES)) {
        const [from, to] = [shownAs(name, before[name]), shownAs(name, after[name])];
        if (from !== to) changes.push({ label, from, to });
    }
    const [fieldsBefore, fieldsAfter] = [record(before.details), record(after.details)];
    for (const field of new Set([...Object.keys(fieldsBefore), ...Object.keys(fieldsAfter)])) {
        const [from, to] = [valueText(fieldsBefore[field]), valueText(fieldsAfter[field])];
        if (from !== to) changes.push({ label: text(names[field]) ?? 'A field', from, to });
    }
    return changes;
}

/**
 * An entry as a sentence. What the server leaves out, because the person may
 * not know it or the client had it blanked, is left out of the sentence too,
 * and nothing says so.
 */
export function describe(entry: DocumentEntry): Told {
    const { action, values } = entry;
    const version = entry.number === null ? 'a Version' : `v${entry.number}`;
    const notes: string[] = [];
    const note = (label: string, value: unknown) => {
        const said = text(value);
        if (said !== null) notes.push(`${label}: ${said}`);
    };
    const tell = (did: string, changes: Changed[] = []): Told => ({ who: whoName(entry.by), did, notes, changes });

    switch (action) {
        case 'document.uploaded':
            return tell(`uploaded ${text(values.filename) ?? 'the file'}`);
        case 'document.filed': {
            const state = values.file_as === 'official' ? ', Official' : values.file_as === 'draft' ? ', as a Draft' : '';
            return tell(`filed it${place('in', values.folder)}${place('as', values.type)}${state}`);
        }
        case 'document.details_changed': {
            const changes = changesOf(values.old, values.new, values.labels);
            return tell('changed the details', changes);
        }
        case 'document.moved':
            return tell(`moved it${place('from', values.from)}${place('to', values.to)}`);
        case 'document.trashed':
            return tell('moved it to Trash');
        case 'document.restored':
            return tell('took it out of Trash');
        case 'version.added':
            return tell(`added ${version}${place('from', values.filename)}`);
        case 'version.marked_official':
            note('Note', values.note);
            return tell(values.old === 'superseded' || values.old === 'withdrawn' ? `restored ${version} as Official` : `marked ${version} Official`);
        case 'version.superseded':
            return { who: null, did: `${version} became Superseded${typeof values.by === 'number' ? ` by v${values.by}` : ''}`, notes, changes: [] };
        case 'version.withdrawn':
            note('Reason', values.reason);
            note('Note', values.note);
            return tell(`withdrew ${version}`);
        case 'version.labels_changed':
            return tell(`changed the labels of ${version}`, changesOf(values.old, values.new));
        case 'version.trashed':
            return tell(`moved ${version} to Trash`);
        case 'version.restored':
            return tell(`took ${version} out of Trash`);
        case 'document.viewed':
        case 'document.downloaded':
            if (entry.device !== null) notes.push([entry.device, entry.ip].filter(Boolean).join(' · '));
            return tell(`${action === 'document.viewed' ? 'viewed' : 'downloaded'} ${version}`);
        default:
            return tell('made a change');
    }
}

/**
 * The Draft the page's main button marks Official (D-158): the newest one,
 * when it is newer than the Official, for someone who may mark it.
 */
export function waitingDraft(versions: VersionRow[]): VersionRow | null {
    const official = versions.find((version) => version.state === 'official')?.number ?? 0;
    const newest = versions.find((version) => version.state === 'draft');
    return newest && newest.number > official && newest.can.mark ? newest : null;
}

/** What marking Version `number` Official changes, before it is done. */
export function markingHint(number: number, official: number | null): string {
    return official === null
        ? `People with View will see v${number}.`
        : `v${official} becomes Superseded, and people with View will see v${number} instead.`;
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
