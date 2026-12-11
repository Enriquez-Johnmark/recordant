export type User = { id: number; name: string; email: string; is_staff: boolean };

/** What the signed-in person may do in their current company (W1.8). */
export type Abilities = {
    use: boolean;
    download: boolean;
    export: boolean;
    admin: boolean;
    inbox_review: boolean;
};

export type SharedProps = {
    name: string;
    auth: { user: User | null; can: Abilities; company: string | null };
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
