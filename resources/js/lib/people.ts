// The People and Roles pages' words and small rules (W1.4, W7.1, D-165).

export type Role = { id: string; name: string; preset: 'admin' | 'staff' | 'viewer' | null; admin: boolean };
export type Member = { id: number; name: string; email: string; role: string; role_id: string; deactivated_at: string | null };
/** Someone who alone manages a Confidential folder, by its name. */
export type OnlyManager = { user_id: number; folder: string };

const counted = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

/** The line under the People page's title. Deactivated people are not members at work. */
export function peopleSummary(members: Member[], waiting: number) {
    const working = members.filter((member) => member.deactivated_at === null).length;
    const people = counted(working, 'member', 'members');
    if (waiting === 0) return `${people}. Invite someone to give them their own sign-in.`;
    return `${people}, ${counted(waiting, 'invitation', 'invitations')} waiting.`;
}

/**
 * The role a new invitation starts with: Staff, whatever the company calls it
 * now. Without it nothing is chosen, so nobody is made an admin by default.
 */
export function defaultRole(roles: Role[]) {
    return roles.find((role) => role.preset === 'staff')?.id ?? '';
}

function listed(names: string[]) {
    if (names.length < 2) return names[0] ?? '';
    return `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
}

/** What an admin should know before deactivating someone who alone manages a Confidential folder. */
export function leavesUnmanaged(member: Member, managers: OnlyManager[]) {
    const folders = managers.filter((manager) => manager.user_id === member.id).map((manager) => manager.folder);
    if (folders.length === 0) return null;
    return `Nobody else manages the Confidential ${folders.length === 1 ? 'folder' : 'folders'} ${listed(folders)}. An admin can still add themselves on the Folders page.`;
}

export type RoleRow = {
    id: string;
    name: string;
    preset: Role['preset'];
    abilities: string[];
    members: number;
    deactivated: number;
    invitations: number;
};

/** Who has a role: "3 people, 1 deactivated, 1 invitation waiting". */
export function roleUse(role: RoleRow) {
    const parts = [
        role.members > 0 && counted(role.members, 'person', 'people'),
        role.deactivated > 0 && `${role.deactivated} deactivated`,
        role.invitations > 0 && `${counted(role.invitations, 'invitation', 'invitations')} waiting`,
    ].filter((part) => part !== false);
    return parts.length === 0 ? 'Nobody has it' : parts.join(', ');
}

/** Whether a role may be deleted: the company's own, and nobody has it or is invited to it. */
export function canDelete(role: RoleRow) {
    return role.preset === null && role.members + role.deactivated + role.invitations === 0;
}
