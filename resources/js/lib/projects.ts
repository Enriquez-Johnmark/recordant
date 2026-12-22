// Projects (W6.2, D-164): what the server sends of them, the address of
// their list, and the words a company can call them by.
import { type ContactKind, kindLabel } from './contacts.ts';
import type { Who } from './document-page.ts';
import { formatDay } from './format.ts';

export type ProjectStatus = 'active' | 'on_hold' | 'closed';

export const STATUSES = [
    { value: 'active', label: 'Active' },
    { value: 'on_hold', label: 'On hold' },
    { value: 'closed', label: 'Closed' },
] as const satisfies readonly { value: ProjectStatus; label: string }[];

export function statusLabel(status: ProjectStatus): string {
    return STATUSES.find(({ value }) => value === status)?.label ?? status;
}

export type ListedProject = {
    id: string;
    name: string;
    code: string | null;
    status: ProjectStatus;
    starts_on: string | null;
    ends_on: string | null;
    contact_id: string | null;
    contact: string | null;
    contact_deleted: boolean;
};

export type Project = ListedProject & { revision: number; added_at: string; added_by: Who };

/** Which statuses the list shows; `open` is those not closed. */
export type Shown = 'open' | ProjectStatus | 'all';

export const SHOWN = [
    { value: 'open', label: 'Not closed' },
    ...STATUSES,
    { value: 'all', label: 'All' },
] as const satisfies readonly { value: Shown; label: string }[];

export type AskedProjects = { q: string | null; status: Shown; contact: string | null };

export type ProjectsPanel = {
    asked: AskedProjects;
    /** The name of the Contact asked for. */
    contact: string | null;
    projects: ListedProject[];
    page: number;
    per_page: number;
    total: number;
    any: boolean;
};

/** The list's address; what is blank or as it always is, is left out. */
export function projectsUrl(asked: Partial<AskedProjects>, page = 1): string {
    const query = new URLSearchParams();
    const text = asked.q?.trim();
    if (text) query.set('q', text);
    if (asked.status && asked.status !== 'open') query.set('status', asked.status);
    if (asked.contact) query.set('contact', asked.contact);
    if (page > 1) query.set('page', String(page));
    return query.size === 0 ? '/projects' : `/projects?${query}`;
}

/** Its days in words: "Jan 5, 2026 to Apr 30, 2026"; none when it has none. */
export function daysOf({ starts_on: start, ends_on: end }: Pick<ListedProject, 'starts_on' | 'ends_on'>): string | null {
    if (start && end) return start === end ? formatDay(start) : `${formatDay(start)} to ${formatDay(end)}`;
    if (start) return `From ${formatDay(start)}`;
    return end ? `Until ${formatDay(end)}` : null;
}

/** What a company calls its Projects. */
export type Word = { one: string; many: string };

export const WORDS: readonly Word[] = [
    { one: 'Project', many: 'Projects' },
    { one: 'Matter', many: 'Matters' },
    { one: 'Case', many: 'Cases' },
    { one: 'Job', many: 'Jobs' },
    { one: 'Loan', many: 'Loans' },
    { one: 'Engagement', many: 'Engagements' },
];

/** The Project as its form holds it: '' is nothing. */
export type ProjectForm = {
    revision: number | null;
    name: string;
    code: string;
    /** The Contact's id, or what was typed when it is none of them: the server says so. */
    contact: string;
    status: ProjectStatus;
    starts_on: string;
    ends_on: string;
    anyway: boolean;
};

export function projectForm(project: Project | null): ProjectForm {
    return {
        revision: project?.revision ?? null,
        name: project?.name ?? '',
        code: project?.code ?? '',
        contact: project?.contact_id ?? '',
        status: project?.status ?? 'active',
        starts_on: project?.starts_on ?? '',
        ends_on: project?.ends_on ?? '',
        anyway: false,
    };
}

/**
 * The end date once `status` is chosen: closing suggests today when there is
 * none and it has started, and choosing another status takes that back.
 */
export function endOnClosing(form: Pick<ProjectForm, 'starts_on' | 'ends_on'>, status: ProjectStatus, today: string, suggested: boolean): string {
    if (status !== 'closed') return suggested ? '' : form.ends_on;
    return form.ends_on === '' && form.starts_on <= today ? today : form.ends_on;
}

export type FoundContact = { id: string; name: string; kind: ContactKind };

export type ContactChoice = { id: string; value: string };

/** What the list offers for `found`: each by its name, told apart by its kind, then by a number, where two share one. */
export function choicesOf(found: readonly FoundContact[]): ContactChoice[] {
    const taken = new Map<string, number>();
    const again = (value: string) => {
        const times = (taken.get(value.toLowerCase()) ?? 0) + 1;
        taken.set(value.toLowerCase(), times);
        return times;
    };
    return found.map(({ id, name, kind }) => {
        const twins = found.filter((other) => other.name.toLowerCase() === name.toLowerCase());
        if (twins.length === 1) return { id, value: name };
        const value = `${name} (${kindLabel(kind)})`;
        const times = again(value);
        return { id, value: times === 1 ? value : `${name} (${kindLabel(kind)}, ${times})` };
    });
}

/** The choice typed in full, whatever the capitals. */
export function chosenFrom(choices: readonly ContactChoice[], text: string): ContactChoice | null {
    const wanted = text.trim().toLowerCase();
    return choices.find(({ value }) => value.toLowerCase() === wanted) ?? null;
}
