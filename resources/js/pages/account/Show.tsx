import { Head, router, useForm, usePage } from '@inertiajs/react';
import { CircleCheck, KeyRound, Monitor, Smartphone, Tablet, TriangleAlert } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { RecoveryCodeList } from '@/components/recovery-code-list';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AccountLayout from '@/layouts/AccountLayout';
import { formatDate, formatTime } from '@/lib/format';
import type { SharedProps } from '@/types';

// The Account page (W1.7, D-141): the person's signed-in devices, their
// two-step sign-in (W1.6, D-144) and their password. Device and password
// actions ask for the current password; two-step changes need a password
// re-entry (D-143).

type Device = {
    description: string;
    ip_address: string | null;
    last_active: string;
    this_device: boolean;
};

type TwoStep = {
    app_since: string | null;
    recovery_left: number;
    recovery_total: number;
    recovery_few: number;
};

function DeviceIcon({ description }: { description: string }) {
    const Icon = /iPad/.test(description) ? Tablet : /iPhone|Android/.test(description) ? Smartphone : Monitor;
    return <Icon className="mt-0.5 size-5 shrink-0 text-muted-foreground" aria-hidden />;
}

type NewApp = { qr: string; secret: string };

export default function Show({ devices, two_step, new_codes, new_app }: {
    devices: Device[];
    two_step: TwoStep;
    new_codes: string[] | null;
    new_app: NewApp | null;
}) {
    const page = usePage<SharedProps>();
    const { auth } = page.props;
    const flash = page.flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;
    const others = devices.filter((device) => !device.this_device).length;

    return (
        <AccountLayout>
            <Head title="Account" />

            <div className="max-w-2xl">
                <h1 className="text-2xl font-semibold tracking-tight">Account</h1>
                <p className="mt-1 text-sm text-muted-foreground">
                    {auth.user?.name} · {auth.user?.email}
                </p>

                <output aria-live="polite" className="block">
                    {status && (
                        <p className="mt-6 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok">
                            <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden />
                            {status}
                        </p>
                    )}
                </output>

                <section aria-labelledby="devices-title" className="mt-8">
                    <h2 id="devices-title" className="text-base font-semibold">Signed-in devices</h2>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        Where you are signed in now. If you don't recognise one, sign out the others and change your password.
                    </p>
                    <div className="mt-4 rounded-lg border bg-card">
                        <ul className="divide-y">
                            {devices.map((device, index) => (
                                <li key={`${device.last_active}-${index}`} className="flex items-start gap-3 px-4 py-3 sm:px-5">
                                    <DeviceIcon description={device.description} />
                                    <div className="min-w-0 flex-1">
                                        <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                                            <span className="font-medium">{device.description}</span>
                                            {device.this_device && (
                                                <span className="rounded-full bg-accent px-2 py-0.5 text-xs font-medium text-foreground">This device</span>
                                            )}
                                        </div>
                                        <p className="mt-0.5 text-sm text-muted-foreground">
                                            {device.ip_address && <span className="font-mono text-[13px]">{device.ip_address}</span>}
                                            {device.ip_address && ' · '}
                                            {device.this_device ? 'Active now' : `Last active ${formatTime(device.last_active)}`}
                                        </p>
                                    </div>
                                </li>
                            ))}
                        </ul>
                        <SignOutOthers others={others} />
                    </div>
                </section>

                <TwoStepSignIn twoStep={two_step} newCodes={new_codes} newApp={new_app} />

                <ChangePassword />
            </div>
        </AccountLayout>
    );
}

function SignOutOthers({ others }: { others: number }) {
    const form = useForm({ current_password: '' });
    const [confirming, setConfirming] = useState(false);
    const passwordInput = useRef<HTMLInputElement>(null);
    const open = confirming || Boolean(form.errors.current_password);

    useEffect(() => {
        if (confirming) passwordInput.current?.focus();
    }, [confirming]);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/account/devices/sign-out', {
            preserveScroll: true,
            onSuccess: () => {
                form.reset();
                setConfirming(false);
            },
            onError: () => form.reset('current_password'),
        });
    }

    function cancel() {
        form.reset();
        form.clearErrors();
        setConfirming(false);
    }

    if (others === 0) {
        return <p className="border-t px-4 py-3 text-sm text-muted-foreground sm:px-5">No other devices are signed in.</p>;
    }

    if (!open) {
        return (
            <div className="border-t px-4 py-3 sm:px-5">
                <Button variant="outline" onClick={() => setConfirming(true)} aria-controls="sign-out-others">
                    Sign out other devices
                </Button>
            </div>
        );
    }

    return (
        <form id="sign-out-others" onSubmit={submit} noValidate className="grid gap-4 border-t bg-muted/60 px-4 py-4 sm:px-5">
            <div className="grid max-w-sm gap-1.5">
                <Label htmlFor="others-password">Your current password</Label>
                <Input id="others-password" ref={passwordInput} type="password" autoComplete="current-password" value={form.data.current_password}
                    aria-invalid={form.errors.current_password ? true : undefined}
                    aria-describedby={form.errors.current_password ? undefined : 'others-password-hint'}
                    onChange={(e) => form.setData('current_password', e.target.value)} />
                {form.errors.current_password ? (
                    <FieldError message={form.errors.current_password} />
                ) : (
                    <p id="others-password-hint" className="text-xs text-muted-foreground">
                        {others === 1 ? 'The other device' : `The ${others} other devices`} will need to sign in again.
                    </p>
                )}
            </div>
            <div className="flex flex-wrap gap-2">
                <Button type="submit" variant="outline" disabled={form.processing}>
                    {form.processing ? 'Signing out…' : 'Sign out other devices'}
                </Button>
                <Button type="button" variant="ghost" onClick={cancel}>Cancel</Button>
            </div>
        </form>
    );
}

function ChangePassword() {
    const form = useForm({ current_password: '', password: '', password_confirmation: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/account/password', {
            preserveScroll: true,
            onSuccess: () => form.reset(),
            onError: () => form.reset('current_password', 'password', 'password_confirmation'),
        });
    }

    return (
        <section aria-labelledby="password-title" className="mt-10">
            <h2 id="password-title" className="text-base font-semibold">Password</h2>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                Changing it signs out your other devices. This one stays signed in.
            </p>
            <form onSubmit={submit} noValidate className="mt-4 grid gap-5 rounded-lg border bg-card p-4 sm:p-5">
                <div className="grid max-w-sm gap-1.5">
                    <Label htmlFor="current_password">Current password</Label>
                    <Input id="current_password" type="password" autoComplete="current-password" value={form.data.current_password}
                        aria-invalid={form.errors.current_password ? true : undefined}
                        onChange={(e) => form.setData('current_password', e.target.value)} />
                    <FieldError message={form.errors.current_password} />
                </div>
                <div className="grid max-w-sm gap-1.5">
                    <Label htmlFor="password">New password</Label>
                    <Input id="password" type="password" autoComplete="new-password" value={form.data.password}
                        aria-invalid={form.errors.password ? true : undefined}
                        aria-describedby={form.errors.password ? undefined : 'password-hint'}
                        onChange={(e) => form.setData('password', e.target.value)} />
                    {form.errors.password ? (
                        <FieldError message={form.errors.password} />
                    ) : (
                        <p id="password-hint" className="text-xs text-muted-foreground">
                            12 characters or more. Not a common password, and not your email address.
                        </p>
                    )}
                </div>
                <div className="grid max-w-sm gap-1.5">
                    <Label htmlFor="password_confirmation">New password again</Label>
                    <Input id="password_confirmation" type="password" autoComplete="new-password" value={form.data.password_confirmation}
                        onChange={(e) => form.setData('password_confirmation', e.target.value)} />
                </div>
                <div>
                    <Button type="submit" disabled={form.processing}>
                        {form.processing ? 'Changing…' : 'Change password'}
                    </Button>
                </div>
            </form>
        </section>
    );
}

function TwoStepSignIn({ twoStep, newCodes, newApp }: { twoStep: TwoStep; newCodes: string[] | null; newApp: NewApp | null }) {
    const few = twoStep.recovery_left <= twoStep.recovery_few;

    return (
        <section aria-labelledby="two-step-title" className="mt-10">
            <h2 id="two-step-title" className="text-base font-semibold">Two-step sign-in</h2>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                After your password, Recordant asks for a code from your authenticator app. If you lose your phone, a recovery code gets you in.
            </p>
            <div className="mt-4 rounded-lg border bg-card">
                <ul className="divide-y">
                    <li className="px-4 py-3 sm:px-5">
                        <div className="flex items-start gap-3">
                            <Smartphone className="mt-0.5 size-5 shrink-0 text-muted-foreground" aria-hidden />
                            <div className="min-w-0 flex-1">
                                <span className="font-medium">Authenticator app</span>
                                <p className="mt-0.5 text-sm text-muted-foreground">
                                    {twoStep.app_since ? `Set up ${formatDate(twoStep.app_since)}` : 'Not set up'}
                                </p>
                            </div>
                        </div>
                        {newApp ? <ReplaceApp newApp={newApp} /> : <StartReplacingApp />}
                    </li>
                    <li className="px-4 py-3 sm:px-5">
                        <div className="flex items-start gap-3">
                            <KeyRound className="mt-0.5 size-5 shrink-0 text-muted-foreground" aria-hidden />
                            <div className="min-w-0 flex-1">
                                <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                                    <span className="font-medium">Recovery codes</span>
                                    {few && (
                                        <span className="inline-flex items-center gap-1 rounded-full bg-warn-soft px-2 py-0.5 text-xs font-medium text-warn">
                                            <TriangleAlert className="size-3" aria-hidden />
                                            Running low
                                        </span>
                                    )}
                                </div>
                                <p className="mt-0.5 text-sm text-muted-foreground">
                                    {twoStep.recovery_left} of {twoStep.recovery_total} left.
                                    {few && ' Make new codes before you run out.'}
                                </p>
                            </div>
                        </div>
                        {newCodes ? <NewCodes codes={newCodes} /> : <MakeNewCodes />}
                    </li>
                </ul>
            </div>
        </section>
    );
}

function MakeNewCodes() {
    const [confirming, setConfirming] = useState(false);
    const [busy, setBusy] = useState(false);
    const reentry = useReentry();
    const confirmButton = useRef<HTMLButtonElement>(null);

    useEffect(() => {
        if (confirming) confirmButton.current?.focus();
    }, [confirming]);

    function make() {
        setBusy(true);
        router.post('/account/recovery-codes', {}, {
            preserveScroll: true,
            onError: (errors) => reentry.askIfNeeded(errors, make),
            onFinish: () => setBusy(false),
        });
    }

    if (!confirming) {
        return (
            <div className="mt-3 pl-8">
                <Button variant="outline" onClick={() => setConfirming(true)} aria-controls="new-codes-confirm">
                    Make new codes
                </Button>
            </div>
        );
    }

    return (
        <div id="new-codes-confirm" className="mt-3 grid gap-3 rounded-md bg-muted/60 px-4 py-3 sm:ml-8">
            <p className="text-sm">Your current recovery codes will stop working, and you will get ten new ones.</p>
            <div className="flex flex-wrap gap-2">
                <Button ref={confirmButton} variant="outline" disabled={busy} onClick={make}>
                    {busy ? 'Making codes…' : 'Make new codes'}
                </Button>
                <Button variant="ghost" onClick={() => setConfirming(false)}>Cancel</Button>
            </div>
            {reentry.dialog}
        </div>
    );
}

function NewCodes({ codes }: { codes: string[] }) {
    const [open, setOpen] = useState(true);
    const heading = useRef<HTMLParagraphElement>(null);

    useEffect(() => {
        heading.current?.focus();
    }, []);

    if (!open) return <MakeNewCodes />;

    return (
        <div className="mt-3 grid gap-3 sm:ml-8">
            <p ref={heading} tabIndex={-1} className="text-sm font-medium outline-none">
                Save these now. This is the only time they are shown.
            </p>
            <RecoveryCodeList codes={codes} />
            <div>
                <Button variant="ghost" onClick={() => setOpen(false)}>I've saved them</Button>
            </div>
        </div>
    );
}

function StartReplacingApp() {
    const [busy, setBusy] = useState(false);
    const reentry = useReentry();

    function start() {
        setBusy(true);
        router.post('/account/authenticator', {}, {
            preserveScroll: true,
            onError: (errors) => reentry.askIfNeeded(errors, start),
            onFinish: () => setBusy(false),
        });
    }

    return (
        <div className="mt-3 pl-8">
            <Button variant="outline" disabled={busy} onClick={start}>
                {busy ? 'Starting…' : 'Replace'}
            </Button>
            {reentry.dialog}
        </div>
    );
}

// A new phone, or a new app: scan the new code; the old app works until a
// code from the new one is accepted.
function ReplaceApp({ newApp }: { newApp: NewApp }) {
    const form = useForm({ code: '' });
    const reentry = useReentry();
    const heading = useRef<HTMLParagraphElement>(null);

    useEffect(() => {
        heading.current?.focus();
    }, []);

    function submit(event?: FormEvent) {
        event?.preventDefault();
        form.post('/account/authenticator/confirm', {
            preserveScroll: true,
            onError: (errors) => {
                if (!reentry.askIfNeeded(errors, () => submit())) form.reset('code');
            },
        });
    }

    return (
        <div className="mt-3 grid gap-4 rounded-md bg-muted/60 px-4 py-4 sm:ml-8">
            <p ref={heading} tabIndex={-1} className="text-sm font-medium outline-none">
                Your current app keeps working until you enter a code from the new one.
            </p>
            <ol className="list-decimal space-y-3 pl-5 text-sm">
                <li>Open the authenticator app on your new phone, or a new app.</li>
                <li>
                    Scan this code.
                    <img src={newApp.qr} alt="QR code for your new authenticator app" className="mt-2 size-40 rounded-md border bg-white p-1" />
                    <span className="mt-2 block text-muted-foreground">
                        Can't scan it? Enter this key: <code className="font-mono text-foreground break-all">{newApp.secret}</code>
                    </span>
                </li>
                <li>Enter the 6-digit code the new app shows.</li>
            </ol>
            <form onSubmit={submit} noValidate className="grid gap-3">
                <div className="grid max-w-sm gap-1.5">
                    <Label htmlFor="new-app-code">6-digit code</Label>
                    <Input id="new-app-code" inputMode="numeric" autoComplete="one-time-code" maxLength={7}
                        className="max-w-48 font-mono tracking-[0.3em]"
                        aria-invalid={form.errors.code ? true : undefined}
                        value={form.data.code} onChange={(e) => form.setData('code', e.target.value)} />
                    <FieldError message={form.errors.code} />
                </div>
                <div className="flex flex-wrap gap-2">
                    <Button type="submit" variant="outline" disabled={form.processing}>
                        {form.processing ? 'Checking…' : 'Replace app'}
                    </Button>
                    <Button type="button" variant="ghost"
                        onClick={() => router.post('/account/authenticator/cancel', {}, { preserveScroll: true })}>
                        Cancel
                    </Button>
                </div>
            </form>
            {reentry.dialog}
        </div>
    );
}
