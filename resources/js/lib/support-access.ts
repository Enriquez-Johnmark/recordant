// What the two Support access pages say (W9.1, D-234): the company's, for its
// admins, and the one in our staff console.
import { formatTime } from './format.ts';

export type SupportRequest = {
    id: string;
    company_id: string;
    /** For our staff; empty on the company's own page. */
    company: string;
    /** For an incident in which no admin can be reached. */
    emergency: boolean;
    staff: string;
    ticket: string;
    reason: string;
    hours: number;
    wants_downloads: boolean;
    downloads: boolean;
    state: 'waiting' | 'open' | 'refused' | 'withdrawn' | 'ended' | 'unanswered' | 'over';
    asked_at: string;
    ends_at: string | null;
    ended_at: string | null;
    decided_by: string | null;
    /** The reader is the one who asked. */
    own: boolean;
    folders: string[];
};

export const STATES: Record<SupportRequest['state'], { label: string; tone: 'ok' | 'warn' | 'neutral' }> = {
    waiting: { label: 'Waiting', tone: 'warn' },
    open: { label: 'Can look now', tone: 'ok' },
    refused: { label: 'Refused', tone: 'neutral' },
    withdrawn: { label: 'Withdrawn', tone: 'neutral' },
    ended: { label: 'Ended', tone: 'neutral' },
    unanswered: { label: 'Not answered', tone: 'neutral' },
    over: { label: 'Over', tone: 'neutral' },
};

export const forHours = (hours: number) => `${hours} hour${hours === 1 ? '' : 's'}`;

/** What was asked for, in one line. */
export const wanted = (one: SupportRequest) =>
    `Asked on ${formatTime(one.asked_at)}, for ${forHours(one.hours)}${one.wants_downloads ? ', and to download files' : ''}.`;

/** What became of it; none while it waits, and for our staff who said yes only in an emergency. */
export function whatBecame(one: SupportRequest): string | null {
    const by = one.decided_by ? ` by ${one.decided_by}` : '';
    const let_in = one.emergency ? `Let in${by} of our staff, without an admin` : `Let in${by}`;
    switch (one.state) {
        case 'waiting':
            return null;
        case 'open':
            return `${let_in}, until ${formatTime(one.ends_at ?? '')}.`;
        case 'over':
            return `${let_in}. It was over on ${formatTime(one.ends_at ?? '')}.`;
        case 'ended':
            return `${let_in}. Ended on ${formatTime(one.ended_at ?? '')}.`;
        case 'refused':
            return `Refused${by}. Nobody was let in.`;
        case 'withdrawn':
            return 'Withdrawn before anyone answered.';
        case 'unanswered':
            return 'Nobody answered within 12 hours, so nobody was let in.';
    }
}

/** What it opens, for the company. */
export function whatItOpens(one: SupportRequest): string | null {
    if (!one.ends_at) return null;
    const downloads = one.downloads ? ' Files could be downloaded.' : '';
    if (one.emergency) return `Every Folder that isn’t Confidential.${downloads}`;
    // An admin may be unable to open a Folder that another one chose.
    return one.folders.length === 0 ? `No Folder that you can open.${downloads}` : `${one.folders.join(', ')}.${downloads}`;
}
