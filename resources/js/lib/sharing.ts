// Share links (W12.1, D-248): what a Document's page and the Company settings
// say of them, and what someone outside is given to see.
import { formatCount, formatDate, formatTime } from './format.ts';
import type { Preview } from './preview.ts';

export type ShareLink = {
    id: string;
    /** The Version it is for. */
    number: number;
    for_whom: string;
    /** Who made it; null when they are not known here any more. */
    by: string | null;
    state: 'works' | 'expired' | 'stopped';
    download: boolean;
    password: boolean;
    expires_at: string;
    /** How often, counted once for each browser and 10 minutes. */
    opened: number;
    opened_at: string | null;
};

export type Sharing = {
    links: ShareLink[];
    /** Whether the person can make one. */
    may: boolean;
    /** How many days one can work. */
    days: number[];
};

/** What whoever opens a link is given. */
export type Shared = {
    company: string;
    by: string;
    title: string;
    name: string;
    size: number;
    media_type: string;
    until: string;
    download: boolean;
    preview: Preview | null;
};

export type By = 'nobody' | 'manage' | 'contribute';

export const SHARED_BY: { by: By; label: string }[] = [
    { by: 'nobody', label: 'Nobody' },
    { by: 'manage', label: 'Whoever manages the Folder' },
    { by: 'contribute', label: 'Whoever can add to the Folder' },
];

/** How long a link works: "7 days". */
export function lasting(days: number): string {
    return days === 1 ? '1 day' : `${days} days`;
}

/** Whether it opens anything, and until when. */
export function stateLine({ state, expires_at }: ShareLink): string {
    if (state === 'works') return `Works until ${formatTime(expires_at)}`;
    if (state === 'expired') return `Expired ${formatDate(expires_at)}`;
    return 'Opens nothing now';
}

/** Why one that has not ended opens nothing; null for one that says it itself. */
export function stoppedWhy({ state, number, by }: ShareLink): string | null {
    if (state !== 'stopped') return null;
    return `Either v${number} is not the Official Version any more, or ${by ?? 'whoever made it'} can’t share this Document any more.`;
}

/** What it lets them do: "v2, to look at and download, with a password". */
export function givesLine({ number, download, password }: ShareLink): string {
    return `v${number}, to look at${download ? ' and download' : ' only'}${password ? ', with a password' : ''}`;
}

export function openedLine({ opened, opened_at: last }: ShareLink): string {
    if (opened === 0 || last === null) return 'Not opened yet';
    return opened === 1 ? `Opened once, ${formatTime(last)}` : `Opened ${formatCount(opened)} times, the last ${formatTime(last)}`;
}
