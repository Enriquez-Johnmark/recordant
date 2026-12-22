// Why the person can open a Folder, and everyone who can (W2.9, D-154): on
// the Folder's Access and settings tab, and on the page of a Document in it,
// whose answers are its Folder's (D-053, D-158).
import { UserRound, Users } from 'lucide-react';
import type { ReactNode } from 'react';
import { type Level, levelLabel, membersLine, type Reason, reasonLine, type Way, waysLine } from '@/lib/folders';

/** Everyone who can open the Folder: the roles that get in, then each person. */
export type Everyone = {
    roles: { id: string; name: string; level: Level; members: number }[];
    people: { id: number; name: string; email: string; level: Level; ways: Way[] }[];
};

/** "Why can I open this?" (W2.9, D-154): every way in, folded shut. */
export function WhyCanIOpen({ why }: { why: Reason[] }) {
    if (why.length === 0) return null;
    return (
        <details className="mt-3 max-w-prose text-sm">
            <summary className="w-fit cursor-pointer rounded-sm font-medium text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">
                Why can I open this?
            </summary>
            <ul className="mt-2 grid list-disc gap-1 pl-5 marker:text-muted-foreground">
                {why.map((reason) => <li key={`${reason.via} ${reason.level}`}>{reasonLine(reason)}</li>)}
            </ul>
            {why.length > 1 && <p className="mt-2 text-muted-foreground">The highest level counts.</p>}
        </details>
    );
}

/**
 * "Everyone who can open it" (W2.9, D-154): what the list above comes to,
 * with the admins no list names, from the same rows the access check uses.
 */
export function EveryoneList({ everyone }: { everyone: Everyone }) {
    const { roles, people } = everyone;

    if (roles.length === 0 && people.length === 0) {
        return <p className="mt-1 text-sm text-muted-foreground">No one can open it now.</p>;
    }
    return (
        <>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                The roles that get in, then each person with every way they do. The highest level counts.
            </p>
            {roles.length > 0 && (
                <ul aria-label="Roles that can open it" className="mt-4 divide-y border-y">
                    {roles.map((role) => (
                        <EntryRow key={role.id} icon={Users} name={role.name} level={levelLabel(role.level)}>{membersLine(role.members)}</EntryRow>
                    ))}
                </ul>
            )}
            {people.length > 0 && (
                <ul aria-label="People who can open it" className="mt-4 divide-y border-y">
                    {people.map((person) => (
                        <EntryRow key={person.id} icon={UserRound} name={person.name} level={levelLabel(person.level)}>
                            <span className="block break-all">{person.email}</span>
                            <span className="block">{waysLine(person.ways)}</span>
                        </EntryRow>
                    ))}
                </ul>
            )}
        </>
    );
}

function EntryRow({ icon: Icon, name, level, children }: { icon: typeof Users; name: string; level: string; children: ReactNode }) {
    return (
        <li className="flex items-start gap-3 py-2.5">
            <Icon className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden />
            <div className="min-w-0 flex-1">
                <div className="text-sm font-medium break-words">{name}</div>
                <div className="text-xs text-muted-foreground">{children}</div>
            </div>
            <span className="shrink-0 text-sm">{level}</span>
        </li>
    );
}
