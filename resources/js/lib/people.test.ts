// W7.1 (D-165): the People and Roles pages' words and small rules.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { canDelete, defaultRole, leavesUnmanaged, type Member, peopleSummary, type Role, type RoleRow, roleUse } from './people.ts';

const member = (id: number, deactivated = false): Member => ({
    id, name: `Person ${id}`, email: `p${id}@example.test`, role: 'Staff', role_id: 's', deactivated_at: deactivated ? '2026-12-01T00:00:00Z' : null,
});
const role = (over: Partial<RoleRow>): RoleRow => ({ id: 'r', name: 'Clerk', preset: null, abilities: ['use'], members: 0, deactivated: 0, invitations: 0, ...over });

test('the summary counts only the people who work here', () => {
    assert.equal(peopleSummary([member(1), member(2, true)], 0), '1 member. Invite someone to give them their own sign-in.');
    assert.equal(peopleSummary([member(1), member(2)], 1), '2 members, 1 invitation waiting.');
});

const admin: Role = { id: 'a', name: 'Admin', preset: 'admin', admin: true };
test('an invitation starts with the Staff preset under any name, and never Admin', () => {
    assert.equal(defaultRole([admin, { id: 'x', name: 'Staff', preset: null, admin: true }, { id: 's', name: 'Team', preset: 'staff', admin: false }]), 's');
    assert.equal(defaultRole([admin]), '');
});

test('deactivating someone names the Confidential folders only this person manages', () => {
    const managers = [{ user_id: 1, folder: 'Board' }, { user_id: 2, folder: 'Legal' }, { user_id: 1, folder: 'Personnel' }];
    assert.ok(leavesUnmanaged(member(1), managers)?.includes('folders Board and Personnel.'));
    assert.ok(leavesUnmanaged(member(2), managers)?.includes('folder Legal.'));
    assert.equal(leavesUnmanaged(member(3), managers), null);
});

test('a role says who has it, and can be deleted only when nobody does', () => {
    assert.equal(roleUse(role({})), 'Nobody has it');
    assert.equal(roleUse(role({ members: 1, deactivated: 2, invitations: 1 })), '1 person, 2 deactivated, 1 invitation waiting');
    assert.equal(canDelete(role({})), true);
    assert.equal(canDelete(role({ preset: 'viewer' })), false);
    assert.equal(canDelete(role({ members: 1 })), false);
    assert.equal(canDelete(role({ deactivated: 1 })), false);
    assert.equal(canDelete(role({ invitations: 1 })), false);
});
