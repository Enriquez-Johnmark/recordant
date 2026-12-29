// Support access in our staff console (W9.1, D-234): ask a company's admins to
// be let in, go in while it lasts, and leave. An emergency takes a second one
// of us in place of an admin. Going in and approving ask for the password when
// it was not typed in the last 10 minutes (W1.9).
import { Head, router, useForm } from '@inertiajs/react';
import { Plus } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { InPlace, useOneOpen } from '@/components/in-place';
import { useReentry } from '@/components/reentry-dialog';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { FormButtons } from '@/components/version-actions';
import ConsoleLayout from '@/layouts/ConsoleLayout';
import { useAsking } from '@/lib/asking';
import { STATES, type SupportRequest, wanted, whatBecame } from '@/lib/support-access';
import type { Company } from '@/types';

type Props = { requests: SupportRequest[]; companies: Company[]; on: boolean; inside: string | null; hours: number; most_hours: number };

const askButton = () => document.querySelector<HTMLElement>('[data-ask]');

export default function Support({ requests, companies, on, inside, hours, most_hours: mostHours }: Props) {
    const { open, toggle, close } = useOneOpen<'ask'>(askButton);
    const [busy, setBusy] = useState(false);
    const [refusal, setRefusal] = useState<string | null>(null);
    const reentry = useReentry();
    useAsking(30_000, ['requests', 'inside'], { autoStart: true });

    function send(url: string, method: 'post' | 'delete' = 'post') {
        router.visit(url, {
            method,
            preserveScroll: true,
            // What was refused is said, and the password asked for, on this page as it is.
            preserveState: true,
            onStart: () => { setBusy(true); setRefusal(null); },
            onFinish: () => setBusy(false),
            onError: (errors) => {
                if (!reentry.askIfNeeded(errors, () => send(url, method))) setRefusal(errors.support ?? null);
            },
        });
    }

    return (
        <ConsoleLayout>
            <Head title="Support access · Staff console" />
            <div className="flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">Support access</h1>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        Look at a company’s records once an admin of it let you in. You can change nothing there, and every page you open is in its Activity log with your name.
                    </p>
                </div>
                {on && companies.length > 0 && <Button data-ask aria-expanded={open === 'ask'} onClick={() => toggle('ask')}><Plus aria-hidden /> Ask a company</Button>}
            </div>
            <FlashStatus />
            {!on && <p className="mt-6 rounded-lg border bg-card p-5 text-sm text-muted-foreground">Support access is turned off, so nobody can ask or go in. Help is by screen-share with the client’s admin.</p>}
            {refusal && <p role="alert" className="mt-6 text-sm text-destructive">{refusal}</p>}
            {open === 'ask' && <InPlace as="h2" title="Ask a company" onClose={close}><Ask companies={companies} hours={hours} mostHours={mostHours} onClose={close} /></InPlace>}

            <section aria-labelledby="list-title" className="mt-6 rounded-lg border bg-card">
                <h2 id="list-title" className="p-5 text-base font-semibold sm:p-6">Last 30 days</h2>
                {requests.length === 0 ? (
                    <p className="border-t p-5 text-sm text-muted-foreground sm:p-6">Nobody has asked.</p>
                ) : (
                    <ul className="divide-y border-t">
                        {requests.map((one) => {
                            const became = whatBecame(one);
                            const address = `/console/companies/${one.company_id}/support/${one.id}`;
                            return (
                                <li key={one.id} className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3 px-5 py-4 sm:px-6">
                                    <div className="min-w-0 max-w-prose basis-72 grow text-sm">
                                        <p className="flex flex-wrap items-center gap-x-3 gap-y-1">
                                            <span className="font-medium break-words">{one.company}</span>
                                            <StatusLabel tone={STATES[one.state].tone}>{STATES[one.state].label}</StatusLabel>
                                        </p>
                                        <p className="mt-1.5 break-words">{one.own ? 'You' : one.staff}, ticket {one.ticket}: {one.reason}</p>
                                        <p className="mt-1.5 text-muted-foreground">{one.emergency ? 'An emergency. ' : ''}{wanted(one)}</p>
                                        {became && <p className="mt-0.5 break-words text-muted-foreground">{became}</p>}
                                    </div>
                                    <div className="flex flex-wrap gap-2">
                                        {one.state === 'open' && one.own && on && (
                                            <Button size="sm" disabled={busy} onClick={() => (inside === one.id ? router.visit('/folders') : send(`/console/support/${one.id}/enter`))}>
                                                {inside === one.id ? 'Go back in' : 'Go in'}<span className="sr-only"> to {one.company}</span>
                                            </Button>
                                        )}
                                        {one.state === 'waiting' && one.emergency && !one.own && on && (
                                            <Button size="sm" disabled={busy} onClick={() => send(`${address}/approve`)}>Approve for 1 hour<span className="sr-only">: {one.company}</span></Button>
                                        )}
                                        {(one.state === 'open' || one.state === 'waiting') && one.own && (
                                            <Button size="sm" variant="outline" disabled={busy} onClick={() => send(address, 'delete')}>
                                                {one.state === 'open' ? 'End access' : 'Withdraw'}<span className="sr-only">: {one.company}</span>
                                            </Button>
                                        )}
                                    </div>
                                </li>
                            );
                        })}
                    </ul>
                )}
            </section>
            {reentry.dialog}
        </ConsoleLayout>
    );
}

function Ask({ companies, hours, mostHours, onClose }: { companies: Company[]; hours: number; mostHours: number; onClose: () => void }) {
    const form = useForm({ ticket: '', reason: '', hours: String(hours), downloads: false, emergency: false });
    const [company, setCompany] = useState('');
    const [missing, setMissing] = useState(false);
    const { data, setData, errors } = form;
    const element = useRef<HTMLFormElement>(null);
    const toFirstWrong = useFirstWrong(element);
    const none = missing && company === '' ? 'Choose a company.' : undefined;
    useEffect(() => element.current?.querySelector<HTMLElement>('button, input')?.focus(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        setMissing(true);
        if (company === '') return toFirstWrong();
        form.post(`/console/companies/${company}/support`, { preserveScroll: true, onSuccess: onClose, onError: toFirstWrong });
    }

    return (
        <form ref={element} onSubmit={submit} noValidate className="grid gap-5">
            <div className="grid gap-5 sm:grid-cols-2">
                <Field id="ask-company" label="Company" error={none}>
                    <Select value={company} onValueChange={setCompany}>
                        <SelectTrigger id="ask-company" className="w-full" {...wrong('ask-company', none)}><SelectValue placeholder="Choose" /></SelectTrigger>
                        <SelectContent>{companies.map(({ id, name }) => <SelectItem key={id} value={id}>{name}</SelectItem>)}</SelectContent>
                    </Select>
                </Field>
                <Field id="ask-ticket" label="Ticket" error={errors.ticket}>
                    <Input id="ask-ticket" maxLength={40} autoComplete="off" value={data.ticket} {...wrong('ask-ticket', errors.ticket)} onChange={(e) => setData('ticket', e.target.value)} />
                </Field>
            </div>
            <Field id="ask-reason" label="What you need to see, and why" hint="Its admins read this, in the email and in their Activity log." error={errors.reason}>
                <textarea id="ask-reason" rows={3} maxLength={500} value={data.reason} {...wrong('ask-reason', errors.reason, true)} onChange={(e) => setData('reason', e.target.value)}
                    className="w-full rounded-md border border-input bg-card px-3 py-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 aria-invalid:border-destructive" />
            </Field>
            <fieldset aria-describedby="ask-how-note" className="grid gap-2">
                <legend className="mb-2 text-sm font-medium">Who lets you in</legend>
                {([[false, 'An admin of the company'], [true, 'A second one of our staff: an emergency, and no admin can be reached']] as const).map(([value, label]) => (
                    <label key={label} htmlFor={`ask-emergency-${value}`} className="flex w-fit items-start gap-2 text-sm">
                        <input type="radio" id={`ask-emergency-${value}`} name="emergency" checked={data.emergency === value} onChange={() => setData('emergency', value)} className="mt-0.5 size-4 shrink-0 accent-primary" />
                        {label}
                    </label>
                ))}
                <p id="ask-how-note" className="max-w-prose text-xs text-muted-foreground">
                    {data.emergency ? 'It lasts 1 hour, opens every Folder that isn’t Confidential and gives no downloads. Every admin is emailed at once, and so are we.' : 'The admin chooses which Folders you can open. Unanswered, it ends after 12 hours.'}
                </p>
            </fieldset>
            {!data.emergency && (
                <div className="grid gap-5">
                    <div className="max-w-40">
                        <Field id="ask-hours" label="For how many hours" error={errors.hours}>
                            <Input id="ask-hours" type="number" min={1} max={mostHours} value={data.hours} {...wrong('ask-hours', errors.hours)} onChange={(e) => setData('hours', e.target.value)} />
                        </Field>
                    </div>
                    <label htmlFor="ask-downloads" className="flex w-fit items-start gap-2 text-sm">
                        <input type="checkbox" id="ask-downloads" checked={data.downloads} onChange={(e) => setData('downloads', e.target.checked)} className="mt-0.5 size-4 shrink-0 accent-primary" />
                        I need to download files
                    </label>
                </div>
            )}
            <FormButtons busy={form.processing} submitLabel="Ask" busyLabel="Asking…" onClose={onClose} />
        </form>
    );
}
