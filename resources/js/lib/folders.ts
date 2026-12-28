// The Folder tree as one person sees it (W2.7, D-151). The server sends only
// the Folders the person can open; one whose parent they cannot open comes
// with no parent, so it is drawn at the top and nothing hints at what is
// above it.

export type Level = 'view' | 'contribute' | 'manage';

/** A Folder the person can open, as the Folders page receives it. */
export type SeenFolder = {
    id: string;
    parent_id: string | null;
    name: string;
    path: string;
    restricted: boolean;
    own_list: boolean;
    /** Confidential (W2.8, D-152): marked, or inside a marked Folder. */
    confidential: boolean;
    marked_confidential: boolean;
    level: Level;
    documents: number;
};

/** The two tabs of a Folder, each with its own address (W2.13, D-158). */
export type FolderTab = 'documents' | 'access';

export function folderUrl(folder: string, tab: FolderTab): string {
    return `/folders?folder=${folder}${tab === 'access' ? '&tab=access' : ''}`;
}

/** A Folder in drawing order, with how deep it sits. */
export type TreeRow = SeenFolder & { depth: number; children: number };

const byName = (a: SeenFolder, b: SeenFolder) => a.name.localeCompare(b.name, 'en', { sensitivity: 'base' }) || a.id.localeCompare(b.id);

/** The Folders in drawing order: each one followed by those inside it, by name. */
export function tree(folders: SeenFolder[]): TreeRow[] {
    const ids = new Set(folders.map((folder) => folder.id));
    const inside = new Map<string | null, SeenFolder[]>();
    for (const folder of folders) {
        // A parent the person cannot see is no parent at all here.
        const parent = folder.parent_id !== null && ids.has(folder.parent_id) ? folder.parent_id : null;
        inside.set(parent, [...(inside.get(parent) ?? []), folder]);
    }
    const rows: TreeRow[] = [];
    const visit = (parent: string | null, depth: number) => {
        for (const folder of (inside.get(parent) ?? []).toSorted(byName)) {
            rows.push({ ...folder, depth, children: inside.get(folder.id)?.length ?? 0 });
            visit(folder.id, depth + 1);
        }
    };
    visit(null, 0);
    return rows;
}

/** `id` and every Folder inside it, as far as the person can see. */
export function within(folders: SeenFolder[], id: string): Set<string> {
    const found = new Set([id]);
    let grew = true;
    while (grew) {
        grew = false;
        for (const folder of folders) {
            if (folder.parent_id !== null && found.has(folder.parent_id) && !found.has(folder.id)) {
                found.add(folder.id);
                grew = true;
            }
        }
    }
    return found;
}

/**
 * Where `folder` can be moved: a Folder the person manages that is not the
 * Folder itself, one inside it, or where it already is. The server checks
 * again, including what the person cannot see.
 */
export function moveTargets(folders: SeenFolder[], folder: SeenFolder): SeenFolder[] {
    const excluded = within(folders, folder.id);
    return tree(folders).filter((target) => target.level === 'manage' && !excluded.has(target.id) && target.id !== folder.parent_id);
}

/** What the person may do in a Folder at `level`, in words. */
export function levelLine(level: Level): string {
    switch (level) {
        case 'view':
            return 'You can open this Folder and the Documents in it.';
        case 'contribute':
            return 'You can open this Folder and file Documents into it.';
        case 'manage':
            return 'You manage this Folder: you can file into it, change it and choose who can open it.';
    }
}

export const LEVELS: { value: Level; label: string; hint: string }[] = [
    { value: 'view', label: 'View', hint: 'Open the Folder and its Documents' },
    { value: 'contribute', label: 'Contribute', hint: 'Also file Documents into it' },
    { value: 'manage', label: 'Manage', hint: 'Also change it and who can open it' },
];

/**
 * Where a Folder stands on Confidential (W2.8, D-152): marked itself;
 * Confidential because a Folder above it is; able to be marked (it has its
 * own list); or following another Folder's list, so it cannot be.
 */
export type Confidentiality = 'marked' | 'inside' | 'can-mark' | 'follows';

export function confidentiality(folder: SeenFolder): Confidentiality {
    if (folder.marked_confidential) return 'marked';
    if (folder.confidential) return 'inside';
    return folder.own_list ? 'can-mark' : 'follows';
}

/** One way into a Folder, and the level it gives (W2.9, D-154). */
export type Way = {
    via: 'person' | 'role' | 'admin' | 'support';
    /** The role it comes from; none for a grant of their own. */
    role: string | null;
    level: Level;
};

/** A way in, with the path of the Folder whose list gives it (none for the admin role). */
export type Reason = Way & { list: string | null };

/** A level as the page names it. */
export const levelLabel = (level: Level): string => LEVELS.find((each) => each.value === level)?.label ?? level;

/** "Why can I open this?": one way in, told to the person themselves. */
export function reasonLine(reason: Reason): string {
    switch (reason.via) {
        case 'person':
            return `${reason.list} gives you ${levelLabel(reason.level)}.`;
        case 'role':
            return `${reason.list} gives the ${reason.role} role ${levelLabel(reason.level)}.`;
        case 'admin':
            return `Your role, ${reason.role}, manages every Folder that isn’t Confidential.`;
        case 'support':
            return `An admin let you in as support, with ${levelLabel(reason.level)}.`;
    }
}

/** "Everyone who can open it": how one person gets in, told to whoever manages the Folder. */
export function waysLine(ways: Way[]): string {
    return ways
        .map((way) => (way.via === 'person' ? `On the list with ${levelLabel(way.level)}` : `${way.role} role: ${levelLabel(way.level)}`))
        .join(' · ');
}

/** How many members a role has, in words. */
export function membersLine(members: number): string {
    if (members === 0) return 'No one has this role yet';
    return members === 1 ? '1 member' : `${members} members`;
}
