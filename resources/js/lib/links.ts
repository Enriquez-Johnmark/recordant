// Links between a Document and the Contacts and Projects it concerns (W6.3,
// D-179): what the server sends of them and how they are chosen.
import type { ContactChoice } from './projects.ts';

export type LinkTo = 'contact' | 'project';

export type LinkType = { id: string; name: string; for_contacts: boolean; for_projects: boolean; retired: boolean };

export type DocumentLink = {
    id: string;
    link_type: string;
    to: LinkTo;
    record_id: string;
    name: string;
    code: string | null;
    /** When the Contact or Project was deleted. */
    deleted_at: string | null;
};

/** A Link as a form holds it: `id` is what was typed when it is none on the list. */
export type ChosenLink = { to: LinkTo; id: string; link_type: string };

export const NO_LINK: ChosenLink = { to: 'contact', id: '', link_type: '' };

/** The most chosen at once while filing, as src/links.rs has it. */
export const MOST_WHILE_FILING = 10;

export function typesFor(types: readonly LinkType[], to: LinkTo): LinkType[] {
    return types.filter((type) => !type.retired && (to === 'contact' ? type.for_contacts : type.for_projects));
}

/** `link` pointing to the other kind: its type stays when it is for that kind too. */
export function pointTo(link: ChosenLink, to: LinkTo, types: readonly LinkType[]): ChosenLink {
    if (link.to === to) return link;
    const kept = typesFor(types, to).some((type) => type.id === link.link_type);
    return { to, id: '', link_type: kept ? link.link_type : '' };
}

/** The Links by type, in the order the server sends them. */
export function byType(links: readonly DocumentLink[]): { type: string; links: DocumentLink[] }[] {
    const groups = new Map<string, DocumentLink[]>();
    for (const link of links) groups.set(link.link_type, [...(groups.get(link.link_type) ?? []), link]);
    return [...groups].map(([type, those]) => ({ type, links: those }));
}

export function recordUrl({ to, record_id }: Pick<DocumentLink, 'to' | 'record_id'>): string {
    return `/${to === 'contact' ? 'contacts' : 'projects'}/${record_id}`;
}

/** What a type is for, where Projects are called `projects`. */
export function usedFor({ for_contacts, for_projects }: Pick<LinkType, 'for_contacts' | 'for_projects'>, projects: string): string {
    if (for_contacts && for_projects) return `Contacts and ${projects}`;
    return for_contacts ? 'Contacts' : projects;
}

export type FoundProject = { id: string; name: string; code: string | null };

/** What the list offers for `found`: name and code, and a number where two still read the same. */
export function projectChoices(found: readonly FoundProject[]): ContactChoice[] {
    const taken = new Map<string, number>();
    return found.map(({ id, name, code }) => {
        const value = code ? `${name} (${code})` : name;
        const times = (taken.get(value.toLowerCase()) ?? 0) + 1;
        taken.set(value.toLowerCase(), times);
        return { id, value: times === 1 ? value : `${value} (${times})` };
    });
}
