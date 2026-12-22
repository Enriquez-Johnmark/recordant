// The Documents on a Contact's or a Project's page (W6.4, D-113, D-180): what
// the server sends, the years they are listed under, and what a file to
// attach still needs.

export type RecordDocument = {
    id: string;
    title: string;
    type_name: string;
    /** How it belongs: each of its Links' types, in one line. */
    link_types: string;
    /** The path of its Folder. */
    folder: string;
    reference: string | null;
    document_date: string | null;
    /** Where it stands in time: its own date or the day it was filed. */
    day: string;
    expired: boolean;
    official: boolean;
    waiting_draft: number | null;
};

/** Counted for the person reading, so it never says there are others. */
export type RecordDocuments = {
    documents: RecordDocument[];
    types: { id: string; name: string; documents: number }[];
    document_type: string | null;
    total: number;
    page: number;
    per_page: number;
};

/** What someone who can file somewhere may choose from. */
export type Attach = {
    document_types: { id: string; name: string; folder: string | null; file_as: string }[];
    folders: { id: string; path: string }[];
    link_types: { id: string; name: string }[];
};

/** Every Document of a list newest first, under its year. */
export function byYear(documents: RecordDocument[]): { year: string; documents: RecordDocument[] }[] {
    const years: { year: string; documents: RecordDocument[] }[] = [];
    for (const document of documents) {
        const year = document.day.slice(0, 4);
        const last = years.at(-1);
        if (last?.year === year) last.documents.push(document);
        else years.push({ year, documents: [document] });
    }
    return years;
}

/** The address of the page at `page` of the list, narrowed to `type`. */
export function documentsUrl(path: string, { type, page = 1 }: { type: string | null; page?: number }): string {
    const asked = new URLSearchParams();
    if (type) asked.set('type', type);
    if (page > 1) asked.set('documents', String(page));
    const query = asked.toString();
    return query ? `${path}?${query}` : path;
}

export type Place = { document_type: string; link_type: string; folder: string };

function only(list: { id: string }[]): string {
    return list.length === 1 ? (list[0]?.id ?? '') : '';
}

/** What the form starts with: whatever there is only one of. */
export function firstPlace({ folders, link_types }: Attach): Place {
    return { document_type: '', link_type: only(link_types), folder: only(folders) };
}

/** `place` with this type, in the Folder the type starts with if it has one. */
export function withType(place: Place, document_type: string, { document_types }: Attach): Place {
    const folder = document_types.find(({ id }) => id === document_type)?.folder;
    return { ...place, document_type, folder: folder ?? place.folder };
}

/** What still has to be chosen, by field. */
export function placeProblems(file: File | null, place: Place): Partial<Record<keyof Place | 'file', string>> {
    return {
        ...(!file && { file: 'Choose a file.' }),
        ...(!place.document_type && { document_type: 'Choose a Document type.' }),
        ...(!place.link_type && { link_type: 'Choose how it belongs.' }),
        ...(!place.folder && { folder: 'Choose a Folder.' }),
    };
}
