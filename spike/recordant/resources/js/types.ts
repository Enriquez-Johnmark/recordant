export type User = { id: number; name: string; email: string };

export type SharedProps = {
    name: string;
    auth: { user: User | null };
};

export type InboxItem = {
    id: string;
    document_id: number | null;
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
