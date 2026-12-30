// Guest upload links (W12.3, D-254): what the page of whoever makes them says,
// and what someone outside is given to see.
import { formatDate, formatTime } from './format.ts';

export type UploadLink = {
    id: string;
    /** Null once nothing they sent is here any more. */
    for_whom: string | null;
    /** What it asks for; null once it ended. */
    needed: string | null;
    by: string | null;
    state: 'works' | 'expired' | 'ended' | 'stopped';
    /** Someone has begun to send. */
    taken: boolean;
    most_files: number;
    megabytes: number;
    expires_at: string;
    /** How many files arrived. */
    files: number;
};

export type LinksPage = {
    links: UploadLink[];
    may: boolean;
    days: number[];
    files: number[];
    megabytes: number[];
};

/** What whoever opens a link is given. */
export type Asked = {
    company: string;
    by: string;
    needed: string;
    left: number;
    megabytes: number;
    until: string;
    sent: { id: string; name: string }[];
};

/** "5 files". */
export function filesOf(count: number): string {
    return count === 1 ? '1 file' : `${count} files`;
}

/** How many still fit: "3 more files" once something was sent. */
export function moreOf(count: number, begun: boolean): string {
    if (!begun) return filesOf(count);
    return count === 1 ? '1 more file' : `${count} more files`;
}

/** "Up to 5 files of 50 MB each". */
export function takesLine(files: number, megabytes: number): string {
    return files === 1 ? `1 file of up to ${megabytes} MB` : `Up to ${files} files of ${megabytes} MB each`;
}

/** Whether it takes files, and until when. */
export function standsLine({ state, taken, expires_at }: UploadLink): string {
    if (state === 'works') return taken ? 'In use now' : `Works until ${formatTime(expires_at)}`;
    if (state === 'stopped') return 'Takes no files now';
    if (state === 'ended') return taken ? 'Used' : 'Ended';
    return `Expired ${formatDate(expires_at)}`;
}

/** How many files came, or that none did. */
export function cameLine({ files, most_files, megabytes, state }: UploadLink): string {
    if (files > 0) return `${filesOf(files)} arrived`;
    return state === 'works' ? takesLine(most_files, megabytes) : 'Nothing arrived';
}
