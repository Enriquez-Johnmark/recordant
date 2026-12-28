import { type Who, whoName } from './document-page.ts';
import { formatDay, formatTime } from './format.ts';

/** What someone did with a Document the person took part in (W10.5, D-228), or that one of its days came near (W10.2, D-229). */
export type Notification = {
    id: string;
    kind: 'filed' | 'version_added' | 'version_official' | 'version_withdrawn' | 'expiry' | 'review' | 'commented' | 'mentioned';
    by: Who;
    document: string;
    title: string;
    number: number | null;
    /** The day a reminder is of. */
    day: string | null;
    at: string;
    /** Not shown before. */
    new: boolean;
};

export type Emails = 'at_once' | 'daily' | 'never';

export const EMAILS: { value: Emails; label: string; meaning: string }[] = [
    { value: 'at_once', label: 'At once', meaning: 'What comes in the same minute is in one email.' },
    { value: 'daily', label: 'Once a day', meaning: 'At 8 in the morning, when there is something new.' },
    { value: 'never', label: 'Never', meaning: 'You see them here only.' },
];

/** What happened, under the Document's title; `today`: the day it is, as YYYY-MM-DD. */
export function happened({ kind, by, number, day, at }: Notification, today: string): string {
    if (day !== null) {
        if (kind === 'review') return `To be reviewed on ${formatDay(day)}`;
        return `${day < today ? 'Expired' : 'Expires'} on ${formatDay(day)}`;
    }
    return `${did(kind, whoName(by), number)}, ${formatTime(at)}`;
}

function did(kind: Notification['kind'], who: string, number: number | null): string {
    if (kind === 'filed') return `${who} filed it`;
    if (kind === 'mentioned') return `${who} mentioned you in a comment`;
    if (kind === 'commented') return `${who} commented on it`;
    if (kind === 'version_added') return `${who} added v${number}`;
    return kind === 'version_official' ? `${who} marked v${number} Official` : `${who} withdrew v${number}`;
}

/** The number beside the page's name: the server counts to 100. */
export function unreadLabel(unread: number): string {
    return unread > 99 ? '99+' : String(unread);
}
