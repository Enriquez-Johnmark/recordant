// The Company settings page (W7.1, D-165): how long people may be idle before
// they are signed out (W1.7), what everyone must sign in with (W15.8), who may
// share Documents with people outside (W12.1), whether people outside can send
// files through a link (W12.3), the weekly email with the Activity log's fingerprint (W11.6), and the company's
// record, which our staff change. Saving asks for the password again when it
// was not typed in the last 10 minutes (W1.9).
import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { FieldError } from '@/components/field-error';
import { FlashStatus } from '@/components/flash-status';
import { useReentry } from '@/components/reentry-dialog';
import { SettingsTabs } from '@/components/settings-tabs';
import { RequiredSignIn } from '@/components/sign-in-accounts';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatTin } from '@/lib/format';
import { type By, SHARED_BY } from '@/lib/sharing';
import type { Provider, With } from '@/lib/sign-in-accounts';

type Settings = {
    name: string;
    legal_name: string | null;
    tin: string | null;
    idle_minutes: number;
    fingerprint_emails: boolean;
    share_links: By;
    upload_links: boolean;
    sign_in_provider: Provider | null;
    sign_in_organisation: string | null;
};

export default function Index({ settings, idle_choices, signed_in_with, sign_in_accounts }: { settings: Settings; idle_choices: number[]; signed_in_with: With | null; sign_in_accounts: boolean }) {
    // A company our staff gave another time keeps it on the list.
    const choices = [...new Set([...idle_choices, settings.idle_minutes])].toSorted((a, b) => a - b);
    const form = useForm({ idle_minutes: settings.idle_minutes });
    const reentry = useReentry();

    function send() {
        form.post('/company-settings', {
            preserveScroll: true,
            onSuccess: () => form.setDefaults(),
            onError: (errors) => reentry.askIfNeeded(errors, send),
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send();
    }

    return (
        <CompanyLayout>
            <Head title="Company settings" />
            <h1 className="text-2xl font-semibold tracking-tight">Company settings</h1>
            <p className="mt-1 text-sm text-muted-foreground">What you change here holds for everyone who works in the company.</p>
            <SettingsTabs current="/company-settings" />
            <FlashStatus />

            <section aria-labelledby="idle-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
                <h2 id="idle-title" className="text-base font-semibold">Signing out when idle</h2>
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                    Someone who does nothing for this long is signed out. Choose a shorter time if people share computers.
                </p>
                <form onSubmit={submit} className="mt-5 flex flex-wrap items-end gap-3">
                    <div className="grid w-full gap-1.5 sm:w-56">
                        <Label htmlFor="idle">Idle time</Label>
                        <Select value={String(form.data.idle_minutes)} onValueChange={(minutes) => form.setData('idle_minutes', Number(minutes))}>
                            <SelectTrigger id="idle" className="w-full" aria-invalid={form.errors.idle_minutes ? true : undefined}><SelectValue /></SelectTrigger>
                            <SelectContent>
                                {choices.map((minutes) => <SelectItem key={minutes} value={String(minutes)}>{minutes} minutes{minutes === 60 && ' (standard)'}</SelectItem>)}
                            </SelectContent>
                        </Select>
                    </div>
                    <Button type="submit" disabled={form.processing || !form.isDirty}>{form.processing ? 'Saving…' : 'Save'}</Button>
                </form>
                {form.errors.idle_minutes && <div className="mt-2"><FieldError message={form.errors.idle_minutes} /></div>}
            </section>

            <RequiredSignIn provider={settings.sign_in_provider} organisation={settings.sign_in_organisation} signedInWith={signed_in_with} offered={sign_in_accounts} />

            <SharingOutside by={settings.share_links} />

            <Receiving on={settings.upload_links} />

            <Fingerprints on={settings.fingerprint_emails} />

            <section aria-labelledby="record-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
                <h2 id="record-title" className="text-base font-semibold">Company record</h2>
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">To correct any of these, write to Recordant support. Our staff change them.</p>
                <dl className="mt-5 grid gap-x-6 gap-y-4 text-sm sm:grid-cols-[10rem_minmax(0,1fr)]">
                    <Fact label="Name">{settings.name}</Fact>
                    <Fact label="Registered name">{settings.legal_name}</Fact>
                    <Fact label="TIN">{settings.tin && <span className="font-mono text-[0.8125rem]">{formatTin(settings.tin)}</span>}</Fact>
                </dl>
            </section>

            {reentry.dialog}
        </CompanyLayout>
    );
}

/** Who may share a Document with someone outside (W12.1, D-248). */
function SharingOutside({ by }: { by: By }) {
    const form = useForm({ by });
    const reentry = useReentry();

    function send() {
        form.post('/company-settings/sharing', {
            preserveScroll: true,
            onSuccess: () => form.setDefaults(),
            onError: (errors) => reentry.askIfNeeded(errors, send),
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send();
    }

    return (
        <section aria-labelledby="sharing-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
            <h2 id="sharing-title" className="text-base font-semibold">Sharing outside the company</h2>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                Whoever you choose can make a link to an Official Version, for someone who has no account here. It works for up to 90 days, and the Activity log says each time it is opened. Out of a Confidential folder only whoever manages it can share, and nobody can whose role doesn’t download.
            </p>
            <form onSubmit={submit} className="mt-5 flex flex-wrap items-end gap-3">
                <div className="grid w-full gap-1.5 sm:w-72">
                    <Label htmlFor="sharing">Who can share</Label>
                    <Select value={form.data.by} onValueChange={(chosen) => form.setData('by', chosen as By)}>
                        <SelectTrigger id="sharing" className="w-full"><SelectValue /></SelectTrigger>
                        <SelectContent>{SHARED_BY.map((one) => <SelectItem key={one.by} value={one.by}>{one.label}</SelectItem>)}</SelectContent>
                    </Select>
                </div>
                <Button type="submit" disabled={form.processing || !form.isDirty}>{form.processing ? 'Saving…' : 'Save'}</Button>
            </form>
            {by !== 'nobody' && form.data.by !== by && (
                <p className="mt-3 max-w-prose text-sm text-warn">Links made by someone who could not share any more open nothing from then on. They work again if you change this back.</p>
            )}
            {form.errors.by && <div className="mt-2"><FieldError message={form.errors.by} /></div>}
            {reentry.dialog}
        </section>
    );
}

/** Whether people may make links through which someone outside sends files (W12.3, D-254). */
function Receiving({ on }: { on: boolean }) {
    const form = useForm({});
    const reentry = useReentry();

    function send() {
        form.transform(() => ({ on: !on }));
        form.post('/company-settings/upload-links', {
            preserveScroll: true,
            onError: (errors) => reentry.askIfNeeded(errors, send),
        });
    }

    return (
        <section aria-labelledby="receiving-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
            <h2 id="receiving-title" className="text-base font-semibold">Files from outside the company</h2>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                {on
                    ? 'Everyone who works here can make a link through which one person outside sends files, once, without an account. The files are checked and wait in the Inbox of whoever made the link. If you turn this off, links that are out take no file any more.'
                    : 'Nobody can make a link through which someone outside sends files. If you turn this on, everyone who works here can, for one person at a time. The files are checked and wait in their Inbox.'}
            </p>
            <Button variant={on ? 'outline' : 'default'} className="mt-5" disabled={form.processing} onClick={send}>{on ? 'Turn upload links off' : 'Turn upload links on'}</Button>
            {reentry.dialog}
        </section>
    );
}

function Fingerprints({ on }: { on: boolean }) {
    const form = useForm({});
    const reentry = useReentry();

    function send() {
        form.transform(() => ({ on: !on }));
        form.post('/company-settings/fingerprints', {
            preserveScroll: true,
            onError: (errors) => reentry.askIfNeeded(errors, send),
        });
    }

    return (
        <section aria-labelledby="fingerprints-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
            <h2 id="fingerprints-title" className="text-base font-semibold">Fingerprint of the Activity log</h2>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                {on
                    ? 'Once a week every admin gets an email with the Activity log’s fingerprint, worked out from all its entries. Whoever keeps those emails can have the log compared with them later.'
                    : 'Nobody gets the weekly email with the Activity log’s fingerprint. With it, an admin can have the log compared later with what it was that week.'}
            </p>
            <Button variant="outline" className="mt-5" disabled={form.processing} onClick={send}>{on ? 'Stop the weekly email' : 'Send it every week'}</Button>
            {reentry.dialog}
        </section>
    );
}

function Fact({ label, children }: { label: string; children: React.ReactNode }) {
    return (
        <div className="contents">
            <dt className="text-muted-foreground max-sm:-mb-3">{label}</dt>
            <dd className="min-w-0 break-words">{children || <span className="text-muted-foreground">Not recorded</span>}</dd>
        </div>
    );
}
