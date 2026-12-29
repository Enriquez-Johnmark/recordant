// An invitation link (W1.4, D-145). It names the company, who invited and the
// role, then offers what fits the visitor: a new person chooses a password and
// goes on to set up two-step sign-in; someone with an account signs in, then
// joins; a staff address, another signed-in account or a link that no longer
// works is explained, with what to do next.
import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout from '@/layouts/AuthLayout';
import { formatTime } from '@/lib/format';

type Invitation = {
    company: string;
    inviter: string | null;
    /** None for a client portal, which is no part of the company (W12.2). */
    role: string | null;
    email: string;
    name: string;
    expires_at: string;
};

type Offer = 'gone' | 'new' | 'sign_in' | 'join' | 'other_account' | 'staff';

type Props = {
    invitation: Invitation | null;
    offer: Offer;
    signed_in_as: string | null;
    gone: string;
};

function invitedBy(invitation: Invitation) {
    const who = invitation.inviter ?? 'An admin';
    return invitation.role ? `${who} invited you to join as ${invitation.role}.` : `${who} invited you to the client portal.`;
}

export default function Show({ invitation, offer, signed_in_as, gone }: Props) {
    // The link itself: the page posts back to it.
    const link = usePage().url.split('?')[0] ?? '';

    if (!invitation || offer === 'gone') {
        return (
            <AuthLayout title="This invitation link no longer works" description={gone}>
                <Head title="Invitation" />
                <p className="text-sm">
                    Links work once, for 7 days, and stop working when a new one is sent.
                </p>
                <p className="mt-4 text-sm">
                    Already joined? <Link href="/login" className="font-medium text-primary underline underline-offset-4">Sign in</Link>
                </p>
            </AuthLayout>
        );
    }

    const title = invitation.role ? `Join ${invitation.company}` : `Client portal of ${invitation.company}`;
    return (
        <AuthLayout title={title} description={invitedBy(invitation)}>
            <Head title={title} />
            {offer === 'new' && <NewPerson link={link} invitation={invitation} />}
            {offer === 'sign_in' && (
                <div className="grid gap-4 text-sm">
                    <p>
                        <span className="font-medium break-all">{invitation.email}</span> already has a Recordant account.
                        Sign in with it to join {invitation.company}.
                    </p>
                    <Button asChild className="w-full">
                        <Link href={`${link}/join`}>Sign in to join</Link>
                    </Button>
                    <Expiry invitation={invitation} />
                </div>
            )}
            {offer === 'join' && <Join link={link} invitation={invitation} />}
            {offer === 'other_account' && (
                <div className="grid gap-4 text-sm">
                    <p>
                        This invitation is for <span className="font-medium break-all">{invitation.email}</span>, but you're
                        signed in as <span className="font-medium break-all">{signed_in_as}</span>.
                        Sign out, then open the link again.
                    </p>
                    <Button variant="outline" className="w-full" onClick={() => router.post('/logout')}>Sign out</Button>
                </div>
            )}
            {offer === 'staff' && (
                <p className="text-sm">
                    This invitation is for a Recordant staff account, which can't belong to a company.
                    Ask the person who invited you to use another email address.
                </p>
            )}
        </AuthLayout>
    );
}

function Expiry({ invitation }: { invitation: Invitation }) {
    return <p className="text-xs text-muted-foreground">This invitation works until {formatTime(invitation.expires_at)}.</p>;
}

function NewPerson({ link, invitation }: { link: string; invitation: Invitation }) {
    const form = useForm({ name: invitation.name, password: '', password_confirmation: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(link, { onFinish: () => form.reset('password', 'password_confirmation') });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4">
            <div className="grid gap-1.5">
                <Label htmlFor="email">Email</Label>
                <Input id="email" type="email" autoComplete="username" readOnly value={invitation.email} />
            </div>
            <div className="grid gap-1.5">
                <Label htmlFor="name">Your name</Label>
                <Input id="name" autoComplete="name" value={form.data.name}
                    aria-invalid={form.errors.name ? true : undefined}
                    onChange={(e) => form.setData('name', e.target.value)} />
                <FieldError message={form.errors.name} />
            </div>
            <div className="grid gap-1.5">
                <Label htmlFor="password">Password</Label>
                <Input id="password" type="password" autoComplete="new-password" maxLength={64} value={form.data.password}
                    aria-invalid={form.errors.password ? true : undefined}
                    aria-describedby={form.errors.password ? undefined : 'password-hint'}
                    onChange={(e) => form.setData('password', e.target.value)} />
                {form.errors.password
                    ? <FieldError message={form.errors.password} />
                    : <p id="password-hint" className="text-xs text-muted-foreground">At least 12 characters. A few unrelated words make a good one.</p>}
            </div>
            <div className="grid gap-1.5">
                <Label htmlFor="password_confirmation">Password again</Label>
                <Input id="password_confirmation" type="password" autoComplete="new-password" value={form.data.password_confirmation}
                    onChange={(e) => form.setData('password_confirmation', e.target.value)} />
            </div>
            <Button type="submit" className="w-full" disabled={form.processing}>
                {form.processing ? 'Joining…' : 'Join and continue'}
            </Button>
            <p className="text-xs text-muted-foreground">
                Next you'll add a second step for signing in: a passkey or an authenticator app.
            </p>
            <Expiry invitation={invitation} />
        </form>
    );
}

function Join({ link, invitation }: { link: string; invitation: Invitation }) {
    const form = useForm({});

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`${link}/join`);
    }

    return (
        <form onSubmit={submit} className="grid gap-4 text-sm">
            <p>
                You're signed in as <span className="font-medium break-all">{invitation.email}</span>.
            </p>
            <Button type="submit" className="w-full" disabled={form.processing}>
                {form.processing ? 'Joining…' : `Join ${invitation.company}`}
            </Button>
            <Expiry invitation={invitation} />
        </form>
    );
}
