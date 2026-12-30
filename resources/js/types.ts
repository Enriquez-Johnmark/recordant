import type { Preview } from '@/lib/preview';
import type { FoundReference } from '@/lib/findings';
import type { SameFile } from '@/lib/same-file';

export type User = { id: number; name: string; email: string; is_staff: boolean };

/** What the signed-in person may do in their current company (W1.8). */
export type Abilities = {
    use: boolean;
    download: boolean;
    export: boolean;
    admin: boolean;
    inbox_review: boolean;
    connect: boolean;
};

/** A company the person works for (W1.5). */
export type Company = { id: string; name: string };

/** The company being worked in and the others the person can switch to (D-146). */
export type Working = Company & {
    others: Company[];
    /** What it calls its Projects (W6.2, D-164): Matter and Matters, for example. */
    projects: { one: string; many: string };
    /** Notifications the person has not read (W10.5), up to 100. */
    unread: number;
    /** Files in the Inbox for them to file (D-111), up to 100. */
    to_file: number;
    /** Its contract has ended: until when its records can be read, and nothing can be changed (W7.3). */
    readable_until: string | null;
    /** For someone of our staff who was let in: until when (W9.1, D-234). */
    support_until: string | null;
};

export type SharedProps = {
    /** Whether pages can be read in Filipino (W15.9). */
    filipino: boolean;
    /** Whether scans can be sent by email (W10.4). */
    scan_to_email: boolean;
    /** Whether there is AI here (W14.1, D-259). */
    ai_help: boolean;
    name: string;
    auth: { user: User | null; can: Abilities; company: Working | null; /** They have the client portal of a company they don't work in (W12.2). */ portal: boolean };
};

export type InboxItem = {
    id: string;
    document_id: string | null;
    filename: string;
    status: 'uploading' | 'quarantined' | 'held' | 'clean' | 'rejected';
    size_bytes: number;
    mime_type: string;
    created_at: string;
    /** Why it is held or was refused. */
    reject_reason: string | null;
    /** Whether it was not accepted and is theirs to put away. */
    can_put_away: boolean;
    /** Its check takes longer than usual. */
    slow: boolean;
    unchecked: Unchecked;
    /** The virus found in it since it arrived (W16.8). */
    virus: string | null;
    uploader: string;
    sha256: string | null;
    signature: Signature;
    /** The Contact or Project whose page it was sent from, while a Link to it can be made. */
    sent_to: string | null;
    /** What someone outside the company sent it for (W12.2, D-250). */
    answers: { from: string; type_id: string | null; to: 'contact' | 'project'; record: string | null; name: string | null } | null;
    /** Whom the upload link is for that it came through (W12.3). */
    sent_through: string | null;
    /** From which address the email is that it came in (W10.4). */
    by_email: string | null;
    /** The same file elsewhere, as far as the person may know of it. */
    same: SameFile[];
    /** Search will miss words of it (W9.4). */
    hard_to_read: boolean;
    /** How many more there are than `same` lists. */
    same_more: number;
    /** The number in a code on it (W14.5), and whether it is still to be looked for. */
    found: {
        reference: FoundReference | null;
        coming: boolean;
        /** The papers a scan looks like it holds, each as `1-4` (W14.4). */
        papers: string[];
    };
    /** What is shown of it (W3.7); none before its turn. */
    preview: Preview | null;
    /** It can be split into several Documents (W14.4). */
    can_split: boolean;
};

/** One taken out of the Inbox, which can be put back until the day it is deleted (W3.7); a scan that was split is kept. */
export type AsideItem = { id: string; filename: string; why: 'same_file' | 'not_needed' | 'split'; by: string; until: string | null };

/** Why a file could not be checked completely (W3.3, D-193); null for one that was. */
export type Unchecked = 'password' | 'unfinished' | null;

/** A file that waits for an admin's decision. */
export type HeldFile = { id: string; filename: string; size_bytes: number; uploader: string; created_at: string; held_for: NonNullable<Unchecked> };

/**
 * Whether a PDF holds a digital signature (W2.11, D-159), and whether it is as
 * it was signed (W14.9, D-227); null when it holds none, and for other files.
 */
export type Signature = 'intact' | 'added_to' | 'changed' | 'unclear' | 'signed' | 'not_checked' | null;

/** The kinds of a Document type's fields (W2.3, D-153). */
export type FieldKind = 'text' | 'number' | 'amount' | 'date' | 'choice' | 'yes_no';

/** A field of a Document type; a choice's options in order. */
export type TypeField = {
    id: string;
    label: string;
    kind: FieldKind;
    options: string[];
    retired: boolean;
    preset_key: string | null;
};

/** A Document's sensitivity label (W2.6, D-157); it changes nobody's access. */
export type Sensitivity = 'public' | 'internal' | 'confidential' | 'sensitive_personal';

/** The Folder each label suggests, only where the person can file into it. */
export type SuggestedFolders = Partial<Record<Sensitivity, string>>;

/** A Folder an admin may choose as a suggestion; `closed`: they know only its name. */
export type SuggestionChoice = { id: string; path: string; closed: boolean };

/** What a label suggests; `hidden`: a Folder whose name this admin may not see. */
export type Suggestion = { sensitivity: Sensitivity; folder: string | null; hidden: boolean };

/** One of the company's Document types, with its fields (W2.3, D-153). */
export type DocumentType = {
    id: string;
    name: string;
    aliases: string[];
    default_file_as: 'official' | 'draft';
    /** The sensitivity label filing starts with (W2.6, D-157). */
    default_sensitivity: Sensitivity | null;
    /** The issue statuses its Versions may have; none, and filing does not ask. */
    issue_statuses: string[];
    usually_on_paper: boolean;
    usually_expires: boolean;
    /** How many days before their expiry date its Documents are reminded of, the longest first (W10.2, D-229). */
    remind_days: number[];
    preset_key: string | null;
    retired: boolean;
    /** Its Versions need approval before they are Official (W10.1, D-233). */
    needs_approval: boolean;
    fields: TypeField[];
};

/** A Folder the person may file into, named by its path from the top (W2.7). */
export type FolderChoice = { id: string; path: string };
