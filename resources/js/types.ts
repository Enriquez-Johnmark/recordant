export type User = { id: number; name: string; email: string; is_staff: boolean };

/** What the signed-in person may do in their current company (W1.8). */
export type Abilities = {
    use: boolean;
    download: boolean;
    export: boolean;
    admin: boolean;
    inbox_review: boolean;
};

/** A company the person works for (W1.5). */
export type Company = { id: string; name: string };

/** The company being worked in and the others the person can switch to (D-146). */
export type Working = Company & { others: Company[] };

export type SharedProps = {
    name: string;
    auth: { user: User | null; can: Abilities; company: Working | null };
};

export type InboxItem = {
    id: string;
    document_id: string | null;
    filename: string;
    status: 'uploading' | 'quarantined' | 'clean' | 'rejected';
    size_bytes: number;
    mime_type: string;
    created_at: string;
    reject_reason: string | null;
    uploader: string;
    sha256: string | null;
};

export type DocumentType = { name: string; file_as: 'official' | 'draft' };

/** A Folder the person may file into, named by its path from the top (W2.7). */
export type FolderChoice = { id: string; path: string };
