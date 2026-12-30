// The people outside the company who have its client portal (W12.2, D-250):
// an admin invites them and ends their access. What each can open is chosen
// on the Access tab of a Folder.
import { Head, Link, router, useForm } from '@inertiajs/react';
import { Send, UserPlus } from 'lucide-react';
import { type FormEvent, useCallback, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { FlashStatus } from '@/components/flash-status';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { PeopleTabs } from '@/components/people-tabs';
import { useReentry } from '@/components/reentry-dialog';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import CompanyLayout from '@/layouts/CompanyLayout';
import { folderUrl } from '@/lib/folders';
import { type OutsidePerson, PEOPLE, personLine } from '@/lib/portal';

export default function Outside({ people, days }: { people: OutsidePerson[]; days: number }) {
    const [inviting, setInviting] = useState(false);
    return (
        <CompanyLayout>
            <Head title="People outside" />
            <div className="flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">People outside the company</h1>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">Clients and others who get your client portal. They see only the Folders opened to them, and send only what you ask them for.</p>
                </div>
                {!inviting && <Button onClick={() => setInviting(true)} aria-expanded={false}><UserPlus aria-hidden /> Invite someone</Button>}
            </div>
            <PeopleTabs current="/people/outside" />
            <FlashStatus />
            {inviting && <Invite days={days} onClose={() => setInviting(false)} />}
            {people.length === 0 ? (
                <p className="mt-6 max-w-prose rounded-md border border-dashed px-4 py-3 text-sm text-muted-foreground">Nobody yet. Invite a client, then open a Folder to them on its Access and settings tab.</p>
            ) : (
                <ul aria-label="People outside the company" className="mt-6 divide-y rounded-lg border bg-card">
                    {people.map((person) => <Person key={person.id} person={person} />)}
                </ul>
            )}
        </CompanyLayout>
    );
}

function Invite({ days, onClose }: { days: number; onClose: () => void }) {
    const form = useForm({ name: '', email: '' });
    const { data, setData, errors } = form;
    const element = useRef<HTMLFormElement>(null);
    const toFirstWrong = useFirstWrong(element);
    const first = useCallback((input: HTMLInputElement | null) => input?.focus(), []);
    const reentry = useReentry();

    function send() {
        form.post('/people/outside', {
            preserveScroll: true,
            onSuccess: onClose,
            onError: (found) => reentry.askIfNeeded(found, send) || toFirstWrong(),
        });
    }

    return (
        <section aria-labelledby="invite-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
            <h2 id="invite-title" className="text-base font-semibold">Invite someone outside</h2>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">We email them a link that works once, for {days} days. They see nothing until you open a Folder to them or ask them for a Document.</p>
            <form ref={element} noValidate className="mt-5 grid gap-x-4 gap-y-5 sm:grid-cols-2" onSubmit={(event: FormEvent) => {
                event.preventDefault();
                send();
            }}>
                <Field id="outside-name" label="Name" error={errors.name}>
                    <Input ref={first} id="outside-name" autoComplete="off" maxLength={255} value={data.name} {...wrong('outside-name', errors.name)} onChange={(e) => setData('name', e.target.value)} />
                </Field>
                <Field id="outside-email" label="Email" error={errors.email}>
                    <Input id="outside-email" type="email" autoComplete="off" spellCheck={false} maxLength={255} value={data.email} {...wrong('outside-email', errors.email)} onChange={(e) => setData('email', e.target.value)} />
                </Field>
                <div className="flex gap-2 sm:col-span-2">
                    <Button type="submit" disabled={form.processing}><Send aria-hidden /> {form.processing ? 'Sending…' : 'Send invitation'}</Button>
                    <Button type="button" variant="ghost" onClick={onClose}>Cancel</Button>
                </div>
            </form>
            {reentry.dialog}
        </section>
    );
}

function Person({ person }: { person: OutsidePerson }) {
    const { id, name, email, state, folders } = person;
    const [confirming, setConfirming] = useState(false);
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const reentry = useReentry();
    const confirm = useCallback((button: HTMLButtonElement | null) => button?.focus(), []);
    const { label, tone } = PEOPLE[state];
    const waiting = state === 'invited' || state === 'expired';

    function post(what: 'invite' | 'end') {
        setBusy(true);
        setProblem(null);
        router.post(`/people/outside/${id}/${what}`, {}, {
            preserveScroll: true,
            onSuccess: () => setConfirming(false),
            // The hour's limit of 20 sends is told on `email`.
            onError: (errors) => reentry.askIfNeeded(errors, () => post(what)) || setProblem(errors.email ?? null),
            onFinish: () => setBusy(false),
        });
    }

    return (
        <li className="grid gap-3 px-5 py-4 text-sm sm:grid-cols-[minmax(0,1fr)_auto] sm:items-start">
            <div className="min-w-0">
                <p className="flex flex-wrap items-center gap-x-3 gap-y-1"><span className="font-medium break-words">{name}</span><StatusLabel tone={tone}>{label}</StatusLabel></p>
                <p className="mt-0.5 text-xs break-all text-muted-foreground">{email}</p>
                <p className="mt-0.5 text-xs text-muted-foreground">{personLine(person)}</p>
                {folders && folders.length > 0 && (
                    <p className="mt-1.5 break-words">
                        Can open {folders.map((folder, place) => (
                            <span key={folder.id}>{place > 0 && ', '}<Link href={folderUrl(folder.id, 'access')} className="text-primary underline underline-offset-4">{folder.name}</Link>{folder.downloads && ' (and download)'}</span>
                        ))}
                    </p>
                )}
            </div>
            {state !== 'ended' && (confirming ? (
                <fieldset className="grid gap-2 sm:justify-items-end">
                    <legend className="sr-only">End the access of {name}?</legend>
                    <p className="max-w-64 text-xs text-muted-foreground sm:text-right">At once, for every Folder. What is asked of them is cancelled. What they sent stays.</p>
                    <div className="flex gap-2">
                        <Button ref={confirm} variant="outline" size="sm" disabled={busy} onClick={() => post('end')}>{busy ? 'Ending…' : 'End access'}</Button>
                        <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirming(false)}>Keep it</Button>
                    </div>
                </fieldset>
            ) : (
                <div className="flex flex-wrap gap-2">
                    {waiting && <Button variant="outline" size="sm" disabled={busy} onClick={() => post('invite')}>{busy ? 'Sending…' : 'Send again'}<span className="sr-only"> to {name}</span></Button>}
                    <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirming(true)}>End access<span className="sr-only"> of {name}</span></Button>
                </div>
            ))}
            {problem && <div className="sm:col-span-2"><FieldError message={problem} /></div>}
            {reentry.dialog}
        </li>
    );
}
