// What the Personal data page shows (src/personal_data.rs, W11.4, D-215).
import type { ActivityItem } from '@/lib/activity';
import type { ContactKind } from '@/lib/contacts';
import type { Fact } from '@/lib/facts';
import { formatCount } from './format.ts';

export type FoundDocument = { id: string; title: string; type_name: string; folder: string; opened_at: string | null; changed_at: string | null };
export type FoundInTrash = { kind: 'document' | 'version'; id: string; title: string; number: number | null; folder: string };
export type FoundContact = { id: string; name: string; kind: ContactKind; deleted: boolean; among_people: boolean };
export type FoundProject = { id: string; name: string; code: string | null; deleted: boolean };
export type FoundFolder = { id: string; path: string };
export type FoundMember = { id: number; name: string; email: string };
/** What someone is asked for in words, of a request still open (W10.3). */
export type FoundRequest = { id: string; to: 'contact' | 'project'; record: string; name: string; needed: string; at: string };
export type FoundComment = { id: string; document: string; title: string; by: string; says: string; at: string };
export type FoundEntry = ActivityItem & { erasable: boolean };

export type Found = {
    documents: FoundDocument[];
    trash: FoundInTrash[];
    contacts: FoundContact[];
    projects: FoundProject[];
    folders: FoundFolder[];
    members: FoundMember[];
    /** Those that name the person, or are about a Contact that does (W14.12). */
    facts: Fact[];
    /** Those that name the person, or that they wrote (W10.6). */
    comments: FoundComment[];
    requests: FoundRequest[];
    /** Legal holds, by their name and reasons (W11.2). */
    holds: { id: string; name: string; reason: string }[];
    kept_longer: { document: string; title: string; reason: string }[];
    /** Who has or had the client portal (W12.2). */
    outside: { id: string; name: string; email: string }[];
    share_links: { document: string; title: string; for_whom: string }[];
    /** By whom one is for, or what it asks for (W12.3). */
    upload_links: { id: string; for_whom: string | null; needed: string | null }[];
    /** Addresses that send files by email (W10.4). */
    mail_senders: { email: string; approved: boolean; messages: number }[];
    entries: FoundEntry[];
    more_documents: boolean;
    more_facts: boolean;
    more_comments: boolean;
    more_entries: boolean;
};

const plural = (count: number, one: string, many: string) => `${formatCount(count)} ${count === 1 ? one : many}`;

/** "Found 12 Documents, 1 Contact and 30 log entries." */
export function foundLine(found: Found, projects: { one: string; many: string }): string {
    const parts = [
        { count: found.documents.length, one: 'Document', many: 'Documents' },
        { count: found.trash.length, one: 'item in Trash', many: 'items in Trash' },
        { count: found.contacts.length, one: 'Contact', many: 'Contacts' },
        { count: found.projects.length, one: projects.one, many: projects.many },
        { count: found.folders.length, one: 'Folder name', many: 'Folder names' },
        { count: found.members.length, one: 'member', many: 'members' },
        { count: found.facts.length, one: 'Fact', many: 'Facts' },
        { count: found.comments.length, one: 'comment', many: 'comments' },
        { count: found.outside.length, one: 'person outside the company', many: 'people outside the company' },
        { count: found.requests.length, one: 'request', many: 'requests' },
        { count: found.holds.length, one: 'legal hold', many: 'legal holds' },
        { count: found.kept_longer.length, one: 'Document kept longer', many: 'Documents kept longer' },
        { count: found.share_links.length, one: 'share link', many: 'share links' },
        { count: found.upload_links.length, one: 'upload link', many: 'upload links' },
        { count: found.mail_senders.length, one: 'sender of files', many: 'senders of files' },
        { count: found.entries.length, one: 'log entry', many: 'log entries' },
    ].filter(({ count }) => count > 0).map(({ count, one, many }) => plural(count, one, many));
    const last = parts.pop();
    if (last === undefined) return 'Nothing you can open names this person.';
    return `Found ${parts.length > 0 ? `${parts.join(', ')} and ` : ''}${last}.`;
}

const listed = (words: string[]) => [words.slice(0, -1).join(', '), ...words.slice(-1)].filter(Boolean).join(' and ');

/** What to say of a list that was cut off, or null. */
export function moreLine(found: Found, most: number): string | null {
    const cut = [found.more_documents ? 'Documents' : null, found.more_facts ? 'Facts' : null, found.more_comments ? 'comments' : null, found.more_entries ? 'log entries' : null].filter((each) => each !== null);
    return cut.length === 0 ? null : `There are more than ${formatCount(most)} ${listed(cut)}, the most one report holds. Type more of the name to narrow it.`;
}

/** Those of the first `most` entries whose details can still be erased. */
export const erasable = (entries: FoundEntry[], most: number) => entries.filter((entry) => entry.erasable).slice(0, most).map((entry) => entry.id);

/** What to say when the report could not be downloaded. */
export function reportRefusal(status: number, detail: unknown, errors: Record<string, string>): string {
    if (errors.names) return errors.names;
    const said = (detail as { message?: unknown } | null)?.message;
    if (status === 429) return 'Too many downloads in a row. Wait a minute, then try again.';
    if (status === 403) return 'Your role no longer allows this. Ask a company admin.';
    // Another company's tab (W1.5), and a report that could not be logged.
    if ((status === 409 || status === 503) && typeof said === 'string' && said !== '') return said;
    return 'The file could not be made. Check your connection, then try again.';
}
