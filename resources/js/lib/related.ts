// Related documents on a Document's page (W9.2, D-166): how a relation
// reads from each side, and finding the other Document.
import { companyHeaders } from './company.ts';
import { formatDay } from './format.ts';

export const RELATIONS = {
    amends: { heading: 'Amends', choice: 'amends' },
    amended_by: { heading: 'Amended by', choice: 'is amended by' },
    replaces: { heading: 'Replaces', choice: 'replaces' },
    replaced_by: { heading: 'Replaced by', choice: 'is replaced by' },
    attachment_of: { heading: 'Attachment of', choice: 'is an attachment of' },
    has_attachment: { heading: 'Attachments', choice: 'has the attachment' },
} as const;

export type Relation = keyof typeof RELATIONS;

export type KnownDocument = { id: string; title: string; type_name: string; reference: string | null; document_date: string | null };

/** A Document related to this one, which the person can open. */
export type RelatedDocument = { id: string; relation: Relation; document: KnownDocument; can_remove: boolean };

/** The related Documents under each relation there is, in the order of the list above. */
export function byRelation(related: RelatedDocument[]): { relation: Relation; documents: RelatedDocument[] }[] {
    return (Object.keys(RELATIONS) as Relation[])
        .map((relation) => ({ relation, documents: related.filter((one) => one.relation === relation) }))
        .filter(({ documents }) => documents.length > 0);
}

/** "Contract · Mar 1, 2026 · REF-1", which tells Documents of one title apart. */
export function aboutDocument({ type_name, document_date, reference }: KnownDocument): string {
    return [type_name, document_date && formatDay(document_date), reference].filter(Boolean).join(' · ');
}

/** Documents the person can open with `text` in their title or reference, other than `document`. */
export async function findDocuments(document: string, text: string, signal: AbortSignal): Promise<KnownDocument[]> {
    const response = await fetch(`/documents/${document}/related?text=${encodeURIComponent(text)}`, {
        credentials: 'same-origin',
        headers: { Accept: 'application/json', ...companyHeaders() },
        signal,
    });
    if (!response.ok) throw new Error(`The server answered ${response.status}.`);
    return ((await response.json()) as { documents: KnownDocument[] }).documents;
}
