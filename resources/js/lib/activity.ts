// The Activity page (W5.4, D-162): its address holds the filters and the
// place in the list, so Back and a bookmark show the same entries, and the
// export asks for exactly what the page shows.
import type { Told } from './document-page.ts';
import { formatDay } from './format.ts';

export type ActivityItem = Told & {
    id: string;
    at: string;
    /** What it is about, with its page when the person can open it. */
    about: { id: string; name: string; href: string | null } | null;
};

/** The filters applied, all but the Document, Folder or Contact, which only the address holds. */
export type Asked = { person: number | null; kind: string | null; from: string | null; to: string | null };

export type Filters = { person: string; kind: string; from: string; to: string };

export type ActivityPage = {
    entries: ActivityItem[];
    asked: Asked;
    /** Narrowed to one Document, Folder or Contact; no name when the person cannot open it. */
    about: { name: string | null } | null;
    people: { id: number; name: string }[];
    kinds: { value: string; label: string }[];
    older: string | null;
    newer: string | null;
};

export function filtersOf(asked: Asked): Filters {
    return { person: asked.person === null ? '' : String(asked.person), kind: asked.kind ?? '', from: asked.from ?? '', to: asked.to ?? '' };
}

/** The Document, Folder or Contact an address of the page is narrowed to. */
export function aboutIn(url: string): string | null {
    return new URLSearchParams(url.split('?')[1] ?? '').get('about') || null;
}

/** The query for these filters; nothing when there are none. */
export function activityQuery(asked: Partial<Filters> & { about?: string | null; before?: string; after?: string }): string {
    const query = new URLSearchParams();
    for (const key of ['about', 'person', 'kind', 'from', 'to', 'before', 'after'] as const) {
        const value = asked[key];
        if (value) query.set(key, value);
    }
    const text = query.toString();
    return text === '' ? '' : `?${text}`;
}

export type ActiveFilter = { clears: 'about' | keyof Filters; label: string };

/** The filters in use, as the page names them. */
export function activeFilters({ asked, about, people, kinds }: Pick<ActivityPage, 'asked' | 'about' | 'people' | 'kinds'>): ActiveFilter[] {
    const active: ActiveFilter[] = [];
    if (about) active.push({ clears: 'about', label: `Everything about ${about.name ?? 'one Document, Folder or Contact'}` });
    if (asked.person !== null) active.push({ clears: 'person', label: people.find(({ id }) => id === asked.person)?.name ?? 'One person' });
    if (asked.kind !== null) active.push({ clears: 'kind', label: kinds.find(({ value }) => value === asked.kind)?.label ?? 'One kind' });
    if (asked.from !== null) active.push({ clears: 'from', label: `From ${formatDay(asked.from)}` });
    if (asked.to !== null) active.push({ clears: 'to', label: `To ${formatDay(asked.to)}` });
    return active;
}

/** Why these days find nothing, before asking the server. */
export function dayProblem({ from, to }: Pick<Filters, 'from' | 'to'>): string | null {
    return from !== '' && to !== '' && from > to ? 'This is before the first day.' : null;
}

/** What to say when the server gives no file; `errors` are its first errors by field. */
export function exportRefusal(status: number, detail: unknown, errors: Record<string, string>): string {
    if (errors.rows) return errors.rows;
    const said = (detail as { message?: unknown } | null)?.message;
    if (status === 429) return 'Too many exports in a row. Wait a minute, then try again.';
    if (status === 403) return 'Your role no longer allows exporting. Ask a company admin.';
    // Another company's tab (W1.5), and an export that could not be logged.
    if ((status === 409 || status === 503) && typeof said === 'string' && said !== '') return said;
    return 'The file could not be made. Check your connection, then try again.';
}

/** The name the server gave the file. */
export function fileName(disposition: string | null): string {
    return /filename="?([\w.-]+)"?/.exec(disposition ?? '')?.[1] ?? 'recordant-activity.csv';
}
