// The People page (W1.4, D-145): a company admin sees who belongs and who has
// been invited, and invites someone into one of the company's roles. The form
// opens in place; sending and re-sending ask for the password again when it
// was not typed in the last 10 minutes (W1.9). Role changes come with W7.1.
import { Head, router, useForm, usePage } from '@inertiajs/react';
import { CircleCheck, Send, UserPlus } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatDate } from '@/lib/format';

type Member = { id: number; name: string; email: string; role: string };
type Invitation = {
    id: string;
    name: string;
    email: string;
    role: string;
    sent_at: string;
    expires_at: string;
    expired: boolean;
};
type Role = { id: string; name: string };

type Props = {
    members: Member[];
    invitations: Invitation[];
    roles: Role[];
    open_limit: number;
    days: number;
};

function summary(members: Member[], invitations: Invitation[]) {
    const people = `${members.length} ${members.length === 1 ? 'member' : 'members'}`;
    if (invitations.length === 0) return `${people}. Invite someone to give them their own sign-in.`;
    const waiting = `${invitations.length} ${invitations.length === 1 ? 'invitation' : 'invitations'} waiting`;
    return `${people}, ${waiting}.`;
}

/** The role a new invitation starts with: Staff when the company has it. */
function defaultRole(roles: Role[]) {
    return (roles.find((role) => role.name === 'Staff') ?? roles[0])?.id ?? '';
}

export default function Index({ members, invitations, roles, days }: Props) {
    const flash = usePage().flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;

    const form = useForm({ name: '', email: '', role: defaultRole(roles) });
    const [inviting, setInviting] = useState(false);
    const nameInput = useRef<HTMLInputElement>(null);
    const fieldErrors = Boolean(form.errors.name || form.errors.email || form.errors.role);
    const formOpen = inviting || fieldErrors;
    const reentry = useReentry();

    useEffect(() => {
        if (inviting) nameInput.current?.focus();
    }, [inviting]);

    function send() {
        form.post('/people/invitations', {
            preserveScroll: true,
            onSuccess: () => {
                form.reset();
                setInviting(false);
            },
            onError: (errors) => reentry.askIfNeeded(errors, send),
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send();
    }

    function close() {
        form.reset();
        form.clearErrors();
        setInviting(false);
    }

    return (
        <CompanyLayout>
            <Head title="People" />

            <div className="flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">People</h1>
                    <p className="mt-1 text-sm text-muted-foreground">{summary(members, invitations)}</p>
                </div>
                {!formOpen && (
                    <Button onClick={() => setInviting(true)} aria-expanded={false} aria-controls="invite">
                        <UserPlus aria-hidden /> Invite someone
                    </Button>
                )}
            </div>

            <output aria-live="polite" className="block">
                {status && (
                    <p className="mt-6 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok">
                        <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden />
                        {status}
                    </p>
                )}
            </output>

            {formOpen && (
                <section id="invite" aria-labelledby="invite-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
                    <h2 id="invite-title" className="text-base font-semibold">Invite someone</h2>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        We email them a link to join. It works once, for {days} days.
                    </p>
                    <form onSubmit={submit} noValidate className="mt-5 grid gap-x-4 gap-y-5 sm:grid-cols-2 lg:grid-cols-[1fr_1fr_12rem]">
                        <div className="grid content-start gap-1.5">
                            <Label htmlFor="name">Name</Label>
                            <Input id="name" ref={nameInput} autoComplete="off" value={form.data.name}
                                aria-invalid={form.errors.name ? true : undefined}
                                onChange={(e) => form.setData('name', e.target.value)} />
                            <FieldError message={form.errors.name} />
                        </div>
                        <div className="grid content-start gap-1.5">
                            <Label htmlFor="email">Email</Label>
                            <Input id="email" type="email" autoComplete="off" spellCheck={false} value={form.data.email}
                                aria-invalid={form.errors.email ? true : undefined}
                                onChange={(e) => form.setData('email', e.target.value)} />
                            <FieldError message={form.errors.email} />
                        </div>
                        <div className="grid content-start gap-1.5">
                            <Label htmlFor="role">Role</Label>
                            <Select value={form.data.role} onValueChange={(role) => form.setData('role', role)}>
                                <SelectTrigger id="role" className="w-full" aria-invalid={form.errors.role ? true : undefined}>
                                    <SelectValue placeholder="Choose a role" />
                                </SelectTrigger>
                                <SelectContent>
                                    {roles.map((role) => <SelectItem key={role.id} value={role.id}>{role.name}</SelectItem>)}
                                </SelectContent>
                            </Select>
                            <FieldError message={form.errors.role} />
                        </div>
                        <div className="flex gap-2 sm:col-span-2 lg:col-span-3">
                            <Button type="submit" disabled={form.processing}>
                                <Send aria-hidden /> {form.processing ? 'Sending…' : 'Send invitation'}
                            </Button>
                            <Button type="button" variant="ghost" onClick={close}>Cancel</Button>
                        </div>
                    </form>
                </section>
            )}

            {invitations.length > 0 && (
                <section aria-labelledby="waiting-title" className="mt-8">
                    <h2 id="waiting-title" className="text-base font-semibold">Invitations waiting</h2>
                    <div className="relative mt-3 overflow-x-auto rounded-lg border bg-card">
                        <table className="w-full min-w-[40rem] text-sm">
                            <thead className="bg-muted text-left">
                                <tr className="border-b">
                                    <th scope="col" className="h-10 px-4 font-medium text-muted-foreground">Person</th>
                                    <th scope="col" className="h-10 px-4 font-medium text-muted-foreground">Role</th>
                                    <th scope="col" className="h-10 px-4 font-medium text-muted-foreground">Link</th>
                                    <th scope="col" className="h-10 px-4"><span className="sr-only">Actions</span></th>
                                </tr>
                            </thead>
                            <tbody>
                                {invitations.map((invitation) => <InvitationRow key={invitation.id} invitation={invitation} />)}
                            </tbody>
                        </table>
                    </div>
                </section>
            )}

            <section aria-labelledby="members-title" className="mt-8">
                <h2 id="members-title" className="text-base font-semibold">Members</h2>
                <div className="relative mt-3 overflow-x-auto rounded-lg border bg-card">
                    <table className="w-full min-w-[32rem] text-sm">
                        <thead className="bg-muted text-left">
                            <tr className="border-b">
                                <th scope="col" className="h-10 px-4 font-medium text-muted-foreground">Name</th>
                                <th scope="col" className="h-10 px-4 font-medium text-muted-foreground">Email</th>
                                <th scope="col" className="h-10 px-4 font-medium text-muted-foreground">Role</th>
                            </tr>
                        </thead>
                        <tbody>
                            {members.map((member) => (
                                <tr key={member.id} className="border-b last:border-0">
                                    <td className="px-4 py-3 font-medium">{member.name}</td>
                                    <td className="px-4 py-3 break-all">{member.email}</td>
                                    <td className="px-4 py-3">{member.role}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            </section>

            {reentry.dialog}
        </CompanyLayout>
    );
}

function InvitationRow({ invitation }: { invitation: Invitation }) {
    const [busy, setBusy] = useState<'resend' | 'cancel' | null>(null);
    const [confirming, setConfirming] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const confirmButton = useRef<HTMLButtonElement>(null);
    const reentry = useReentry();

    useEffect(() => {
        if (confirming) confirmButton.current?.focus();
    }, [confirming]);

    function resend() {
        setBusy('resend');
        setProblem(null);
        router.post(`/people/invitations/${invitation.id}/resend`, {}, {
            preserveScroll: true,
            // The hour's limit of 20 sends is reported on `email`.
            onError: (errors) => reentry.askIfNeeded(errors, resend) || setProblem(errors.email ?? null),
            onFinish: () => setBusy(null),
        });
    }

    function cancel() {
        setBusy('cancel');
        router.delete(`/people/invitations/${invitation.id}`, {
            preserveScroll: true,
            onFinish: () => setBusy(null),
        });
    }

    return (
        <tr className="border-b transition-colors last:border-0 hover:bg-muted/50">
            <td className="px-4 py-3">
                <div className="font-medium">{invitation.name}</div>
                <div className="mt-0.5 text-xs break-all text-muted-foreground">{invitation.email}</div>
            </td>
            <td className="px-4 py-3">{invitation.role}</td>
            <td className="px-4 py-3 whitespace-nowrap">
                {invitation.expired ? (
                    <span className="inline-flex items-center gap-1.5 rounded-full bg-warn-soft px-2 py-0.5 text-xs font-medium text-warn">
                        <span className="size-1.5 rounded-full bg-warn" aria-hidden />
                        Expired {formatDate(invitation.expires_at)}
                    </span>
                ) : (
                    <span className="text-muted-foreground">Works until {formatDate(invitation.expires_at)}</span>
                )}
                <div className="mt-0.5 text-xs text-muted-foreground">Sent {formatDate(invitation.sent_at)}</div>
            </td>
            <td className="px-4 py-3">
                {confirming ? (
                    <fieldset className="grid justify-items-end gap-2">
                        <legend className="sr-only">Cancel the invitation to {invitation.name}?</legend>
                        <p className="text-right text-xs text-muted-foreground">Its link stops working at once.</p>
                        <div className="flex gap-2">
                            <Button ref={confirmButton} variant="outline" size="sm" disabled={busy !== null} onClick={cancel}>
                                {busy === 'cancel' ? 'Cancelling…' : 'Cancel invitation'}
                            </Button>
                            <Button variant="ghost" size="sm" disabled={busy !== null} onClick={() => setConfirming(false)}>Keep it</Button>
                        </div>
                    </fieldset>
                ) : (
                    <div className="flex justify-end gap-2">
                        <Button variant="outline" size="sm" disabled={busy !== null} onClick={resend}>
                            {busy === 'resend' ? 'Sending…' : 'Re-send'}
                            <span className="sr-only"> the invitation to {invitation.name}</span>
                        </Button>
                        <Button variant="ghost" size="sm" disabled={busy !== null} onClick={() => setConfirming(true)}>
                            Cancel<span className="sr-only"> the invitation to {invitation.name}</span>
                        </Button>
                    </div>
                )}
                {problem && <div className="mt-2 text-right"><FieldError message={problem} /></div>}
                {reentry.dialog}
            </td>
        </tr>
    );
}
