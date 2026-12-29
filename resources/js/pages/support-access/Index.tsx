// The Support access page (W9.1, D-234): a company's admins see who of our
// staff asks to look at records here and why, choose the Folders they may
// open, and end it at any moment. Letting someone in asks for the password
// when it was not typed in the last 10 minutes (W1.9).
import { Head, router, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { Field, wrong } from '@/components/form-field';
import { InPlace, useOneOpen } from '@/components/in-place';
import { useReentry } from '@/components/reentry-dialog';
import { SettingsTabs } from '@/components/settings-tabs';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { FormButtons } from '@/components/version-actions';
import CompanyLayout from '@/layouts/CompanyLayout';
import { useAsking } from '@/lib/asking';
import type { SeenFolder } from '@/lib/folders';
import { STATES, type SupportRequest, wanted, whatBecame, whatItOpens } from '@/lib/support-access';

const heading = () => document.querySelector<HTMLElement>('h1');

export default function Index({ requests, folders, on, hours_to_answer: hoursToAnswer }: { requests: SupportRequest[]; folders: SeenFolder[]; on: boolean; hours_to_answer: number }) {
    const { open, toggle, close } = useOneOpen<string>(heading);
    const [busy, setBusy] = useState(false);
    const [refusal, setRefusal] = useState<string | null>(null);
    // Access ends by itself, and a request may be withdrawn meanwhile.
    useAsking(60_000, ['requests'], { autoStart: true });

    const send = (one: SupportRequest, what: 'refuse' | 'end') =>
        router.post(`/support-access/${one.id}/${what}`, {}, {
            preserveScroll: true,
            onStart: () => { setBusy(true); setRefusal(null); },
            onFinish: () => setBusy(false),
            onError: (errors) => setRefusal(errors.support ?? null),
        });

    return (
        <CompanyLayout>
            <Head title="Support access" />
            <h1 tabIndex={-1} className="text-2xl font-semibold tracking-tight outline-none">Company settings</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                Our support staff can’t see any of your records unless you let them in. They can then look and change nothing, and every page they open is in your Activity log.
            </p>
            <SettingsTabs current="/support-access" />
            <FlashStatus />
            {refusal && <p role="alert" className="mt-6 text-sm text-destructive">{refusal}</p>}

            <section aria-labelledby="requests-title" className="mt-6 rounded-lg border bg-card">
                <h2 id="requests-title" className="p-5 text-base font-semibold sm:p-6">Requests</h2>
                {requests.length === 0 ? (
                    <p className="border-t p-5 text-sm text-muted-foreground sm:p-6">
                        {on ? `Nobody has asked. When someone of ours does, you get an email and have ${hoursToAnswer} hours to answer.` : 'Our staff can’t ask to be let in for now.'}
                    </p>
                ) : (
                    <ul className="divide-y border-t">
                        {requests.map((one) => {
                            const became = whatBecame(one);
                            const opens = whatItOpens(one);
                            return (
                                <li key={one.id} className="px-5 py-4 sm:px-6">
                                    <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
                                        <div className="min-w-0 max-w-prose basis-72 grow text-sm">
                                            <p className="flex flex-wrap items-center gap-x-3 gap-y-1">
                                                <span className="font-medium break-words">{one.staff}, ticket {one.ticket}</span>
                                                <StatusLabel tone={STATES[one.state].tone}>{STATES[one.state].label}</StatusLabel>
                                            </p>
                                            <p className="mt-1.5 break-words whitespace-pre-line">{one.reason}</p>
                                            <p className="mt-1.5 text-muted-foreground">{one.emergency ? 'An emergency. ' : ''}{wanted(one)}</p>
                                            {became && <p className="mt-0.5 break-words text-muted-foreground">{became}</p>}
                                            {opens && <p className="mt-0.5 break-words text-muted-foreground">Opens: {opens}</p>}
                                        </div>
                                        {one.state === 'waiting' && !one.emergency && on && (
                                            <div className="flex gap-2">
                                                <Button variant="outline" size="sm" disabled={busy} aria-expanded={open === one.id} onClick={() => toggle(one.id)}>Let in…</Button>
                                                <Button variant="ghost" size="sm" disabled={busy} onClick={() => send(one, 'refuse')}>Refuse</Button>
                                            </div>
                                        )}
                                        {one.state === 'open' && <Button variant="outline" size="sm" disabled={busy} onClick={() => send(one, 'end')}>End access</Button>}
                                    </div>
                                    {open === one.id && one.state === 'waiting' && (
                                        <InPlace title={`Let ${one.staff} in`} hint="Choose the Folders they need. Without any, they see only what everyone here sees, such as Contacts." onClose={close}>
                                            <LetIn request={one} folders={folders} onClose={close} />
                                        </InPlace>
                                    )}
                                </li>
                            );
                        })}
                    </ul>
                )}
            </section>
        </CompanyLayout>
    );
}

function LetIn({ request, folders, onClose }: { request: SupportRequest; folders: SeenFolder[]; onClose: () => void }) {
    const form = useForm<{ hours: string; downloads: boolean; folders: string[] }>({ hours: String(request.hours), downloads: false, folders: [] });
    const { data, setData, errors } = form;
    const reentry = useReentry();
    const id = `let-in-${request.id}`;
    const problem = (errors as Record<string, string | undefined>).support;

    function send() {
        form.post(`/support-access/${request.id}/approve`, {
            preserveScroll: true,
            onSuccess: onClose,
            onError: (refused) => reentry.askIfNeeded(refused, send),
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send();
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-5">
            <fieldset>
                <legend className="text-sm font-medium">Folders they can open</legend>
                <p className="mt-1 max-w-prose text-xs text-muted-foreground">
                    Each opens with the Folders inside it. One inside with its own list of people stays closed unless you choose it too. They see Official Versions, and no Drafts.
                </p>
                {folders.length === 0 ? (
                    <p className="mt-3 text-sm text-muted-foreground">You manage no Folder here.</p>
                ) : (
                    <div className="mt-3 grid max-h-72 gap-2.5 overflow-y-auto rounded-md border p-3">
                        {folders.map((folder) => (
                            <label key={folder.id} htmlFor={`${id}-${folder.id}`} className="flex min-w-0 items-start gap-2 text-sm">
                                <input type="checkbox" id={`${id}-${folder.id}`} checked={data.folders.includes(folder.id)} className="mt-0.5 size-4 shrink-0 accent-primary"
                                    onChange={(e) => setData('folders', e.target.checked ? [...data.folders, folder.id] : data.folders.filter((other) => other !== folder.id))} />
                                <span className="min-w-0 break-words">{folder.path}{folder.confidential && <span className="text-muted-foreground"> (Confidential)</span>}</span>
                            </label>
                        ))}
                    </div>
                )}
            </fieldset>
            {request.wants_downloads && (
                <label htmlFor={`${id}-downloads`} className="flex w-fit items-start gap-2 text-sm">
                    <input type="checkbox" id={`${id}-downloads`} checked={data.downloads} onChange={(e) => setData('downloads', e.target.checked)} className="mt-0.5 size-4 shrink-0 accent-primary" />
                    They may download files from these Folders
                </label>
            )}
            <div className="max-w-40">
                <Field id={`${id}-hours`} label="For how many hours" hint={`At most ${request.hours}, as asked.`} error={errors.hours}>
                    <Input id={`${id}-hours`} type="number" min={1} max={request.hours} value={data.hours} {...wrong(`${id}-hours`, errors.hours, true)} onChange={(e) => setData('hours', e.target.value)} />
                </Field>
            </div>
            {problem && <p role="alert" className="text-sm text-destructive">{problem}</p>}
            <FormButtons busy={form.processing} submitLabel="Let them in" busyLabel="Letting them in…" onClose={onClose} />
            {reentry.dialog}
        </form>
    );
}
