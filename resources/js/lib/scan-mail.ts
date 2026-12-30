// Scan-to-email (W10.4, D-256): what its page says of the emails that arrived.
// Nothing here comes from the text of one: that is never kept.
import { formatDate } from './format.ts';

/** Someone whose files are taken without asking. */
export type Sender = {
    id: string;
    email: string;
    /** In whose Inbox they wait. */
    to: string;
    /** Whether that person works here now. */
    works: boolean;
};

export type Mail = {
    id: string;
    /** Null once nothing of it is here any more, or when it can't be read. */
    from: string | null;
    /** Whether it is from there: the mail service looked. */
    proven: boolean;
    files: number;
    arrived_at: string;
    state: 'held' | 'let_in' | 'taken' | 'nothing' | 'removed';
    why: 'sender' | 'unproven' | 'person' | 'no_file' | 'too_many' | 'gone' | null;
    to: string | null;
    to_id: number | null;
    decided_by: string | null;
};

export type MailPage = {
    address: string | null;
    senders: Sender[];
    people: { id: number; name: string }[];
    messages: Mail[];
    most: number;
};

/** After how many days a held email is removed (DAYS in src/scan_mail.rs). */
const DAYS = 30;

export function filesIn(count: number): string {
    if (count === 0) return 'No file';
    return count === 1 ? '1 file' : `${count} files`;
}

/** Why an email waits for an admin. */
export function heldWhy({ why, from }: Mail): string {
    if (from === null) return 'It doesn’t say clearly who sent it.';
    switch (why) {
        case 'unproven': return 'It says it is from this address, but nothing proves that. Someone else may have written it.';
        case 'person': return 'Its sender is approved, but the person whose Inbox it goes to can’t use the Inbox now.';
        default: return 'Nobody approved this sender.';
    }
}

/** The day a held email is removed if nobody decides. */
export function removedOn({ arrived_at }: Mail): string {
    const day = new Date(new Date(arrived_at).getTime() + DAYS * 24 * 60 * 60 * 1000);
    return formatDate(day.toISOString());
}

/** What became of an email that no longer waits. */
export function becameLine({ state, why, to, decided_by }: Mail): string {
    if (state === 'removed') return decided_by ? `Removed by ${decided_by}` : `Removed after ${DAYS} days`;
    if (state === 'let_in') return decided_by ? `Let in by ${decided_by}. Its files are on their way.` : 'Let in. Its files are on their way.';
    if (state === 'taken' && to) return decided_by ? `Sent to the Inbox of ${to}, let in by ${decided_by}` : `Sent to the Inbox of ${to}`;
    if (state === 'taken') return 'Sent to an Inbox';
    if (why === 'too_many') return 'Not taken: an email can bring up to 50 files.';
    if (why === 'gone') return 'Not taken: the email was no longer there. Send it again.';
    return 'Nothing to take: it had no file.';
}
