// What the pages of industry packs hold and say (W13.1, D-238).
import { splitAliases, splitOptions } from './document-types.ts';
import type { FactKind, UsualFact } from './facts.ts';
import type { CountFrom, Rule } from './retention.ts';

type Standing = 'new' | 'left_out' | 'there' | 'name_taken' | 'closed';
type OfferedField = { label: string; kind: string };
export type OfferedType = {
    key: string;
    name: string;
    aliases: string[];
    standing: Standing;
    /** What the company calls it, when it is there. */
    called: string | null;
    fields: OfferedField[];
    new_fields: OfferedField[];
    /** The names of the Facts it usually says. */
    facts: string[];
    new_facts: string[];
    keep: Rule | null;
};
export type OfferedFolder = { key: string; name: string; parent: string | null; standing: Standing };
type Word = { one: string; many: string };
export type Listed = { id: string; name: string; about: string; on: boolean; news: boolean };
export type Offer = Listed & {
    number: number;
    withdrawn: boolean;
    word: { word: Word; now: Word; suggested: boolean } | null;
    types: OfferedType[];
    folders: OfferedFolder[];
};

/** What the admin ticked, by the keys of the pack. */
export type Chosen = { number: number; word: boolean; types: string[]; fields: string[]; keep: string[]; folders: string[] };

/** Whether a type that is there can get something more. */
export const hasNew = (type: OfferedType) => type.new_fields.length + type.new_facts.length > 0;

export const canAdd = (standing: Standing) => standing === 'new' || standing === 'left_out';

/**
 * What is ticked when the page opens: what the company was not shown before.
 * A retention period never is: it is the company's own decision.
 */
export function atFirst(pack: Offer): Chosen {
    const added = (parts: { key: string; standing: Standing }[]) => (pack.withdrawn ? [] : parts.filter(({ standing }) => standing === 'new').map(({ key }) => key));
    const folders = added(pack.folders);
    const orphan = (key: string) => {
        const parent = pack.folders.find((one) => one.key === key)?.parent;
        return pack.folders.some((one) => one.key === parent && one.standing === 'left_out');
    };
    return {
        number: pack.number,
        word: pack.word?.suggested ?? false,
        types: added(pack.types),
        fields: pack.news ? pack.types.filter(hasNew).map(({ key }) => key) : [],
        keep: [],
        folders: folders.filter((key) => !orphan(key)),
    };
}

const toggled = (list: string[], key: string, on: boolean) => (on ? [...new Set([...list, key])] : list.filter((one) => one !== key));

/** Ticking a Folder ticks the one it goes in; clearing one clears those in it. */
export function tickFolder(folders: OfferedFolder[], ticked: string[], key: string, on: boolean): string[] {
    const parent = folders.find((one) => one.key === key)?.parent ?? null;
    if (on) {
        const above = folders.find((one) => one.key === parent);
        return toggled(above && canAdd(above.standing) ? toggled(ticked, above.key, true) : ticked, key, true);
    }
    const inside = new Set(folders.filter((one) => one.parent === key).map((one) => one.key));
    return toggled(ticked, key, false).filter((one) => !inside.has(one));
}

/** Leaving a type out leaves its retention suggestion out too. */
export function tickType(chosen: Chosen, key: string, on: boolean): Chosen {
    return { ...chosen, types: toggled(chosen.types, key, on), keep: on ? chosen.keep : toggled(chosen.keep, key, false) };
}

export function tick(chosen: Chosen, list: 'fields' | 'keep', key: string, on: boolean): Chosen {
    return { ...chosen, [list]: toggled(chosen[list], key, on) };
}

/** Whether anything is ticked. */
export const some = (chosen: Chosen) => chosen.word || [chosen.types, chosen.fields, chosen.keep, chosen.folders].some((list) => list.length > 0);

export const listed = (fields: OfferedField[]) => fields.map(({ label }) => label).join(', ');

/** What a type that is there would get, and how its box is labelled. */
export function newInType(type: OfferedType): { label: string; note: string } {
    const fields = type.new_fields.map(({ label }) => label);
    const all = [...fields, ...type.new_facts];
    const what = type.new_facts.length === 0 ? 'field' : fields.length === 0 ? 'usual Fact' : null;
    return {
        label: what === null ? 'Add its new fields and usual Facts' : `Add its new ${what}${all.length === 1 ? '' : 's'}`,
        note: all.join(', '),
    };
}

/** Why a type or a Folder can't be ticked; none when it can. */
export function standingLine(part: { standing: Standing; name: string; called?: string | null }, what: 'Document type' | 'Folder'): string | null {
    if (part.standing === 'there') return part.called && part.called !== part.name ? `You have it, as “${part.called}”.` : 'You have it.';
    if (part.standing === 'name_taken') return `You already have a ${what} of this name, so this one is left out.`;
    if (part.standing === 'closed') return 'It goes in a Folder that you do not manage.';
    return null;
}

// The pack builder of our staff.

type Settings = {
    name: string;
    aliases: string[];
    default_file_as: string;
    default_sensitivity: string | null;
    issue_statuses: string[];
    usually_on_paper: boolean;
    usually_expires: boolean;
    remind_days: number[];
};
export type Draft = {
    name: string;
    about: string;
    word: Word | null;
    types: (Settings & { key: string; keep: Rule | null; fields: { key: string; kind: string; label: string; options: string[] }[]; facts: ({ key: string } & UsualFact)[] })[];
    folders: { key: string; name: string; inside: { key: string; name: string }[] }[];
};
export type PackRow = { id: string; name: string; number: number | null; published_at: string | null; withdrawn: boolean; changed: boolean };
export type Pack = PackRow & { edits: number; draft: Draft };

/** A row as typed. `id` is the page's own, so that a row keeps its place in React; `key` is none until it is saved. */
export type FieldRow = { id: number; key: string | null; label: string; kind: string; options: string };
export type FactRow = { id: number; key: string | null; name: string; kind: FactKind; unit: string; several: boolean };
export type TypeRow = {
    id: number;
    key: string | null;
    name: string;
    aliases: string;
    draft: boolean;
    sensitivity: string;
    issue_statuses: string;
    on_paper: boolean;
    expires: boolean;
    remind_days: string;
    keep_years: string;
    keep_from: CountFrom | '';
    keep_source: string;
    fields: FieldRow[];
    facts: FactRow[];
};
type SubfolderRow = { id: number; key: string | null; name: string };
export type FolderRow = SubfolderRow & { inside: SubfolderRow[] };
export type Typed = { name: string; about: string; one: string; many: string; types: TypeRow[]; folders: FolderRow[] };

let last = 0;
/** An id no other row of the page has. */
export const nextId = () => {
    last += 1;
    return last;
};

export const newField = (): FieldRow => ({ id: nextId(), key: null, label: '', kind: 'text', options: '' });
export const newFact = (): FactRow => ({ id: nextId(), key: null, name: '', kind: 'text', unit: '', several: false });
export const newFolder = (): FolderRow => ({ id: nextId(), key: null, name: '', inside: [] });
export const newType = (): TypeRow => ({
    id: nextId(), key: null, name: '', aliases: '', draft: false, sensitivity: '', issue_statuses: '', on_paper: false, expires: false, remind_days: '30', keep_years: '', keep_from: '', keep_source: '', fields: [], facts: [],
});

/** The saved draft as the form has it. */
export function typed({ name, about, word, types, folders }: Draft): Typed {
    return {
        name,
        about,
        one: word?.one ?? '',
        many: word?.many ?? '',
        types: types.map((type) => ({
            id: nextId(),
            key: type.key,
            name: type.name,
            aliases: type.aliases.join(', '),
            draft: type.default_file_as === 'draft',
            sensitivity: type.default_sensitivity ?? '',
            issue_statuses: type.issue_statuses.join('\n'),
            on_paper: type.usually_on_paper,
            expires: type.usually_expires,
            remind_days: type.remind_days.join(', '),
            keep_years: type.keep ? String(type.keep.years) : '',
            keep_from: type.keep?.from ?? '',
            keep_source: type.keep?.source ?? '',
            fields: type.fields.map((field) => ({ id: nextId(), key: field.key, label: field.label, kind: field.kind, options: field.options.join('\n') })),
            facts: type.facts.map((fact) => ({ id: nextId(), key: fact.key, name: fact.name, kind: fact.kind, unit: fact.unit ?? '', several: fact.several })),
        })),
        folders: folders.map((top) => ({ id: nextId(), key: top.key, name: top.name, inside: top.inside.map((sub) => ({ id: nextId(), ...sub })) })),
    };
}

/** The form as the server reads it. */
export function sent({ types, folders, ...pack }: Typed) {
    return {
        ...pack,
        types: types.map(({ id: _, fields, facts, ...type }) => ({
            ...type,
            aliases: splitAliases(type.aliases),
            sensitivity: type.sensitivity || null,
            issue_statuses: splitOptions(type.issue_statuses),
            remind_days: splitAliases(type.remind_days),
            keep_from: type.keep_from || null,
            fields: fields.map(({ id: __, ...field }) => ({ ...field, options: field.kind === 'choice' ? splitOptions(field.options) : [] })),
            facts: facts.map(({ id: __, ...fact }) => fact),
        })),
        folders: folders.map(({ key, name, inside }) => ({ key, name, inside: inside.map((sub) => ({ key: sub.key, name: sub.name })) })),
    };
}

/** `list` with the one that has `id` changed, or without it. */
export function changed<Row extends { id: number }>(list: Row[], id: number, change: Partial<Row> | null): Row[] {
    return change === null ? list.filter((row) => row.id !== id) : list.map((row) => (row.id === id ? { ...row, ...change } : row));
}

const count = (list: unknown[], one: string) => (list.length === 1 ? `1 ${one}` : `${list.length} ${one}s`);

/** What a type has, on one line of the builder. */
export function typeLine({ fields, facts, keep_years: years }: TypeRow): string {
    return [count(fields, 'field'), facts.length > 0 && count(facts, 'usual Fact'), years.trim() !== '' && 'retention suggested'].filter(Boolean).join(', ');
}

/** How a pack stands, in the console. */
export function packState({ number, withdrawn, changed: draft }: PackRow): { tone: 'ok' | 'warn' | 'neutral'; label: string } {
    if (number === null) return { tone: 'neutral', label: 'Not published' };
    if (withdrawn) return { tone: 'neutral', label: 'Not offered' };
    return draft ? { tone: 'warn', label: `Version ${number}, with changes waiting` } : { tone: 'ok', label: `Version ${number}` };
}
