// One person on the People page (W7.1, D-165). "Manage" opens, in place, what
// an admin can do for them: another role, a reset of their two-step sign-in,
// and ending or giving back their access. Each asks for the password again
// when it was not typed in the last 10 minutes (W1.9). Nobody manages
// themselves here: another admin does.
import { router } from '@inertiajs/react';
import { type ReactNode, useCallback, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { useReentry } from '@/components/reentry-dialog';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { formatDate } from '@/lib/format';
import type { Member, Role } from '@/lib/people';

type Action = 'role' | 'reset' | 'deactivate' | 'reactivate';

export function MemberRow({ member, roles, isMe, warning }: { member: Member; roles: Role[]; isMe: boolean; warning: string | null }) {
    const [open, setOpen] = useState(false);
    const opener = useRef<HTMLButtonElement>(null);
    const panel = `member-${member.id}`;

    const close = useCallback(() => {
        setOpen(false);
        requestAnimationFrame(() => opener.current?.focus());
    }, []);

    return (
        <li className="px-4 py-3">
            <div className="grid gap-x-4 gap-y-2 sm:grid-cols-[minmax(0,1fr)_minmax(0,14rem)_5.5rem] sm:items-center">
                <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                        <span className="text-sm font-medium break-words">{member.name}</span>
                        {isMe && <span className="rounded-full bg-muted px-2 py-0.5 text-xs font-medium">You</span>}
                    </div>
                    <div className="mt-0.5 text-xs break-all text-muted-foreground">{member.email}</div>
                </div>
                <div className="min-w-0 text-sm">
                    <div className="break-words">{member.role}</div>
                    {member.deactivated_at && (
                        <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1">
                            <StatusLabel tone="warn">Deactivated</StatusLabel>
                            <span className="text-xs text-muted-foreground">since {formatDate(member.deactivated_at)}</span>
                        </div>
                    )}
                </div>
                {!isMe && (
                    <div className="sm:text-right">
                        <Button ref={opener} variant="outline" size="sm" aria-expanded={open} aria-controls={open ? panel : undefined} onClick={() => (open ? close() : setOpen(true))}>
                            {open ? 'Close' : 'Manage'}<span className="sr-only"> {member.name}</span>
                        </Button>
                    </div>
                )}
            </div>
            {open && <MemberPanel id={panel} member={member} roles={roles} warning={warning} onClose={close} />}
        </li>
    );
}

function MemberPanel({ id, member, roles, warning, onClose }: { id: string; member: Member; roles: Role[]; warning: string | null; onClose: () => void }) {
    const [role, setRole] = useState(member.role_id);
    const [busy, setBusy] = useState<Action | null>(null);
    const [problem, setProblem] = useState<{ action: Action; message: string } | null>(null);
    const reentry = useReentry();
    const working = member.deactivated_at === null;
    const chosen = roles.find((each) => each.id === role);
    const wasAdmin = roles.find((each) => each.id === member.role_id)?.admin ?? false;

    function send(action: Action, path: string, data: Record<string, string | boolean>) {
        setBusy(action);
        setProblem(null);
        router.post(`/people/${member.id}/${path}`, data, {
            preserveScroll: true,
            onSuccess: onClose,
            onError: (errors) => {
                if (reentry.askIfNeeded(errors, () => send(action, path, data))) return;
                setProblem({ action, message: errors.role ?? errors.member ?? 'That didn’t work. Reload the page and try again.' });
            },
            onFinish: () => setBusy(null),
        });
    }

    const problemWith = (action: Action) => (problem?.action === action ? <div className="mt-2"><FieldError message={problem.message} /></div> : null);

    return (
        <section id={id} aria-label={`Manage ${member.name}`} className="mt-4 divide-y border-t">
            <Row title="Role" text={working ? 'What they can do here. It counts from their next click.' : 'The role they will have when they are reactivated.'}>
                <div className="flex flex-wrap items-end gap-2">
                    <div className="grid w-full gap-1.5 sm:w-56">
                        <Label htmlFor={`${id}-role`} className="sr-only">Role of {member.name}</Label>
                        <Select value={role} onValueChange={setRole}>
                            <SelectTrigger id={`${id}-role`} className="w-full"><SelectValue /></SelectTrigger>
                            <SelectContent>
                                {roles.map((each) => <SelectItem key={each.id} value={each.id}>{each.name}</SelectItem>)}
                            </SelectContent>
                        </Select>
                    </div>
                    <Button variant="outline" disabled={busy !== null || role === member.role_id} onClick={() => send('role', 'role', { role })}>
                        {busy === 'role' ? 'Changing…' : 'Change role'}
                    </Button>
                </div>
                {chosen?.admin && !wasAdmin && (
                    <p className="mt-2 max-w-prose text-xs text-muted-foreground">
                        They will run the company: its people, roles and settings, and every Folder except Confidential ones.
                    </p>
                )}
                {problemWith('role')}
            </Row>
            {working && (
                <Row title="Two-step sign-in" text="For someone who lost their phone and their recovery codes.">
                    <Confirm label="Reset" about={`two-step sign-in of ${member.name}`} confirm="Reset two-step sign-in" doing="Resetting…"
                        text="They are signed out everywhere and set it up again when they next sign in. We tell them by email." busy={busy === 'reset'} disabled={busy !== null}
                        onConfirm={() => send('reset', 'two-step-reset', {})} />
                    {problemWith('reset')}
                </Row>
            )}
            {working ? (
                <Row title="Access" text="Their name stays on everything they did.">
                    <Confirm label="Deactivate" about={member.name} confirm="Deactivate" doing="Deactivating…" danger
                        text="They can’t open anything here from their next click. You can reactivate them later, with the same role and Folders." warning={warning}
                        busy={busy === 'deactivate'} disabled={busy !== null} onConfirm={() => send('deactivate', 'deactivated', { deactivated: true })} />
                    {problemWith('deactivate')}
                </Row>
            ) : (
                <Row title="Access" text="They get back their role, and the Folders they could open.">
                    <Button variant="outline" size="sm" disabled={busy !== null} onClick={() => send('reactivate', 'deactivated', { deactivated: false })}>
                        {busy === 'reactivate' ? 'Reactivating…' : 'Reactivate'}<span className="sr-only"> {member.name}</span>
                    </Button>
                    {problemWith('reactivate')}
                </Row>
            )}
            {reentry.dialog}
        </section>
    );
}

function Row({ title, text, children }: { title: string; text: string; children: ReactNode }) {
    return (
        <div className="grid gap-x-6 gap-y-3 py-4 last:pb-1 md:grid-cols-[14rem_minmax(0,1fr)]">
            <div>
                <h3 className="text-sm font-medium">{title}</h3>
                <p className="mt-0.5 text-xs text-muted-foreground">{text}</p>
            </div>
            <div className="min-w-0">{children}</div>
        </div>
    );
}

/** A button that says what it will do before it does it. */
function Confirm({ label, about, confirm, doing, text, warning = null, danger = false, busy, disabled, onConfirm }: {
    label: string;
    about: string;
    confirm: string;
    doing: string;
    text: string;
    warning?: string | null;
    danger?: boolean;
    busy: boolean;
    disabled: boolean;
    onConfirm: () => void;
}) {
    const [asking, setAsking] = useState(false);
    const first = useRef<HTMLButtonElement>(null);
    const opener = useRef<HTMLButtonElement>(null);

    useEffect(() => {
        if (asking) first.current?.focus();
    }, [asking]);

    if (!asking) {
        return (
            <Button ref={opener} variant="outline" size="sm" disabled={disabled} onClick={() => setAsking(true)}>
                {label}<span className="sr-only"> {about}</span>
            </Button>
        );
    }
    return (
        <fieldset className="grid gap-3">
            <legend className="sr-only">{label} {about}?</legend>
            <p className="max-w-prose text-sm">{text}</p>
            {warning && <p className="max-w-prose rounded-md bg-warn-soft px-3 py-2 text-sm text-warn">{warning}</p>}
            <div className="flex flex-wrap gap-2">
                <Button ref={first} variant={danger ? 'destructive' : 'outline'} size="sm" disabled={disabled} onClick={onConfirm}>
                    {busy ? doing : confirm}{confirm === label && <span className="sr-only"> {about}</span>}
                </Button>
                <Button variant="ghost" size="sm" disabled={disabled} onClick={() => {
                    setAsking(false);
                    requestAnimationFrame(() => opener.current?.focus());
                }}>Cancel</Button>
            </div>
        </fieldset>
    );
}
