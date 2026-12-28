import { type Who, whoName } from './document-page.ts';

/** What someone did with a Document the person took part in (W10.5, D-228). */
export type Notification = {
    id: string;
    kind: 'filed' | 'version_added' | 'version_official' | 'version_withdrawn';
    by: Who;
    document: string;
    title: string;
    number: number | null;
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

/** What happened, under the Document's title. */
export function happened({ kind, by, number }: Notification): string {
    const who = whoName(by);
    if (kind === 'filed') return `${who} filed it`;
    if (kind === 'version_added') return `${who} added v${number}`;
    return kind === 'version_official' ? `${who} marked v${number} Official` : `${who} withdrew v${number}`;
}

/** The number beside the page's name: the server counts to 100. */
export function unreadLabel(unread: number): string {
    return unread > 99 ? '99+' : String(unread);
}
