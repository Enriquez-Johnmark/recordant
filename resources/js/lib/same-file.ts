// What is said of the same file twice in a company (W3.8, D-194).

/** A Document that holds the same file as an Inbox item, which the person may know of. */
export type SameFile = {
    id: string;
    title: string;
    /** The Folder's path; none in the Inbox. */
    folder: string | null;
    place: 'filed' | 'inbox' | 'trash';
    can_link: boolean;
};

/** Where a copy stays when something in Trash is deleted permanently. */
export type Elsewhere = { titles: string[]; hidden: boolean; inbox: boolean };

const SHOWN = 3;

/** Said to an admin before they delete: what is deleted here stays there. */
export function elsewhereLine({ titles, hidden, inbox }: Elsewhere): string {
    const where = titles.slice(0, SHOWN).map((title) => `“${title}”`);
    if (titles.length > SHOWN) where.push(`${titles.length - SHOWN} more`);
    if (inbox) where.push('an Inbox item');
    if (hidden) where.push('a Document you can’t open');
    const last = where.pop();
    const listed = where.length > 0 ? `${where.join(', ')} and ${last}` : last;
    return `The same file is also in ${listed}. It stays there.${hidden ? ' Whoever manages that Document’s Folder decides about it.' : ''}`;
}

/** Where the other one is, under its title. */
export function placeLine({ folder, place }: Pick<SameFile, 'folder' | 'place'>): string {
    if (place === 'inbox') return 'Also waiting in your Inbox';
    return place === 'trash' ? `In Trash, from ${folder}` : `In ${folder}`;
}
