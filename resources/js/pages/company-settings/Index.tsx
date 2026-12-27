// The Company settings page (W7.1, D-165): how long people may be idle before
// they are signed out (W1.7), and the company's record, which our staff
// change. Saving asks for the password again when it was not typed in the
// last 10 minutes (W1.9).
import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { FieldError } from '@/components/field-error';
import { FlashStatus } from '@/components/flash-status';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatCount, formatTin } from '@/lib/format';

type Settings = { name: string; legal_name: string | null; tin: string | null; idle_minutes: number };

type Reading = { waiting: number; this_month: number; last_month: number };

export default function Index({ settings, idle_choices, reading }: { settings: Settings; idle_choices: number[]; reading: Reading }) {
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

            <section aria-labelledby="record-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
                <h2 id="record-title" className="text-base font-semibold">Company record</h2>
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">To correct any of these, write to Recordant support. Our staff change them.</p>
                <dl className="mt-5 grid gap-x-6 gap-y-4 text-sm sm:grid-cols-[10rem_minmax(0,1fr)]">
                    <Fact label="Name">{settings.name}</Fact>
                    <Fact label="Legal name">{settings.legal_name}</Fact>
                    <Fact label="TIN">{settings.tin && <span className="font-mono text-[0.8125rem]">{formatTin(settings.tin)}</span>}</Fact>
                </dl>
            </section>

            <section aria-labelledby="reading-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
                <h2 id="reading-title" className="text-base font-semibold">Reading for search</h2>
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">We read the text of every file on our own servers. Pages that are scans or photos are counted here.</p>
                <dl className="mt-5 grid gap-x-6 gap-y-4 text-sm sm:grid-cols-[10rem_minmax(0,1fr)]">
                    <Fact label="Waiting to be read">{reading.waiting === 0 ? 'Nothing' : files(reading.waiting)}</Fact>
                    <Fact label="Read this month">{pages(reading.this_month)}</Fact>
                    <Fact label="Read last month">{pages(reading.last_month)}</Fact>
                </dl>
            </section>
            {reentry.dialog}
        </CompanyLayout>
    );
}

const files = (count: number) => (count === 1 ? '1 file' : `${formatCount(count)} files`);
const pages = (count: number) => (count === 1 ? '1 page' : `${formatCount(count)} pages`);

function Fact({ label, children }: { label: string; children: React.ReactNode }) {
    return (
        <div className="contents">
            <dt className="text-muted-foreground max-sm:-mb-3">{label}</dt>
            <dd className="min-w-0 break-words">{children || <span className="text-muted-foreground">Not recorded</span>}</dd>
        </div>
    );
}
