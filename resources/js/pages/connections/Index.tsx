// The Connections page (W15.1, D-240): the other software that works in the
// company, each with a key of its own, in the name of whoever made it. An
// admin has it in Company settings and sees every one; someone else whose
// role may connect software sees their own. A key is shown once, right after
// it is made. Making one asks for the password when it was not typed in the
// last 10 minutes (W1.9).
import { Head, router, useForm } from '@inertiajs/react';
import { Check, Copy, KeyRound, Plus } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { FlashStatus } from '@/components/flash-status';
import { Field, wrong } from '@/components/form-field';
import { InPlace, useOneOpen } from '@/components/in-place';
import { useReentry } from '@/components/reentry-dialog';
import { SettingsTabs } from '@/components/settings-tabs';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { FormButtons } from '@/components/version-actions';
import CompanyLayout from '@/layouts/CompanyLayout';
import { canDo, canEnd, type Connection, lasting, madeLine, SCOPES, STATES, usedLine } from '@/lib/connections';

type Props = {
    connections: Connection[];
    new_key: string | null;
    /** Whether the list has everyone's. */
    everyones: boolean;
    can_download: boolean;
    days: number[];
    most: number;
    address: string;
};

const newButton = () => document.querySelector<HTMLElement>('[data-new-connection]');

export default function Index({ connections, new_key: newKey, everyones, can_download: canDownload, days, most, address }: Props) {
    const { open, toggle, close } = useOneOpen<string>(newButton);
    const full = connections.filter(canEnd).length >= most;
    const about = (
        <>
            Other software can read and send records here with a key of its own, in the name of whoever made it. It reaches the Folders they can open and no others.{' '}
            <a href="/api-reference" className="text-foreground underline underline-offset-4">What it can ask for</a>
        </>
    );

    return (
        <CompanyLayout>
            <Head title="Connections" />
            <h1 className="text-2xl font-semibold tracking-tight">{everyones ? 'Company settings' : 'Connections'}</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">{about}</p>
            {everyones && <SettingsTabs current="/connections" />}
            <FlashStatus />
            {newKey && <NewKey key={newKey} secret={newKey} address={address} />}

            <section aria-labelledby="connections-title" className="mt-6 rounded-lg border bg-card">
                <div className="flex flex-wrap items-center justify-between gap-3 p-5 sm:p-6">
                    <h2 id="connections-title" className="text-base font-semibold">{everyones ? 'Connections' : 'Your connections'}</h2>
                    {!full && open !== 'new' && <Button data-new-connection aria-expanded={false} onClick={() => toggle('new')}><Plus aria-hidden /> New connection</Button>}
                    {full && <p className="text-sm text-muted-foreground">There are {most}, the most there can be. End one to make another.</p>}
                </div>
                {open === 'new' && (
                    <div className="border-t px-5 pb-5 sm:px-6 sm:pb-6">
                        <InPlace title="New connection" hint="Make one for each piece of software, so that you can end one and leave the others." onClose={close}>
                            <Make canDownload={canDownload} days={days} onClose={close} />
                        </InPlace>
                    </div>
                )}
                {connections.length === 0
                    ? <p className="border-t p-5 text-sm text-muted-foreground sm:p-6">No software is connected.</p>
                    : <ul className="divide-y border-t">{connections.map((one) => <Row key={one.id} one={one} />)}</ul>}
            </section>
        </CompanyLayout>
    );
}

/** The one time the key is there to be read. */
function NewKey({ secret, address }: { secret: string; address: string }) {
    const [copied, setCopied] = useState(false);
    const title = useRef<HTMLHeadingElement>(null);

    useEffect(() => title.current?.focus(), []);
    useEffect(() => {
        if (!copied) return undefined;
        const timer = setTimeout(() => setCopied(false), 2000);
        return () => clearTimeout(timer);
    }, [copied]);

    async function copy() {
        await navigator.clipboard.writeText(secret);
        setCopied(true);
    }

    return (
        <section aria-labelledby="new-key-title" className="mt-6 rounded-lg border border-warn/25 bg-warn-soft p-5 sm:p-6">
            <h2 id="new-key-title" ref={title} tabIndex={-1} className="flex items-center gap-2 text-base font-semibold text-warn outline-none">
                <KeyRound className="size-4 shrink-0" aria-hidden /> Copy the key now
            </h2>
            <p className="mt-1 max-w-prose text-sm text-warn">
                It is shown this once. Put it in the other software’s settings, and nowhere else: whoever has it can do what the connection can.
            </p>
            <div className="mt-4 flex flex-wrap items-center gap-2">
                <code data-new-key className="min-w-0 rounded-md border bg-card px-3 py-2 font-mono text-sm break-all text-foreground">{secret}</code>
                <Button type="button" variant="outline" onClick={copy}>
                    {copied ? <Check aria-hidden /> : <Copy aria-hidden />}
                    {copied ? 'Copied' : 'Copy'}
                </Button>
            </div>
            <p className="mt-3 text-sm text-warn">The software sends its requests to <span className="break-all">{`${window.location.origin}${address}`}</span></p>
            <output aria-live="polite" className="sr-only">{copied ? 'Key copied' : ''}</output>
        </section>
    );
}

function Row({ one }: { one: Connection }) {
    const [ending, setEnding] = useState(false);
    const [busy, setBusy] = useState(false);
    const confirm = useRef<HTMLButtonElement>(null);
    const button = useRef<HTMLButtonElement>(null);
    const state = STATES[one.state];

    useEffect(() => {
        if (ending) confirm.current?.focus();
    }, [ending]);

    function end() {
        router.delete(`/connections/${one.id}`, { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false) });
    }

    function keep() {
        setEnding(false);
        requestAnimationFrame(() => button.current?.focus());
    }

    return (
        <li className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3 px-5 py-4 sm:px-6">
            <div className="min-w-0 max-w-prose basis-72 grow text-sm">
                <p className="flex flex-wrap items-center gap-x-3 gap-y-1">
                    <span className="font-medium break-words">{one.name}</span>
                    <StatusLabel tone={state.tone}>{state.label}</StatusLabel>
                </p>
                <p className="mt-1.5">{canDo(one.scopes)}</p>
                {one.state === 'idle' && <p className="mt-0.5">Whoever made it can’t connect software now. It works again when they can.</p>}
                <p className="mt-0.5 break-words text-muted-foreground">{madeLine(one)} {usedLine(one)} The key ends in <span className="font-mono">{one.key_end}</span>.</p>
            </div>
            {canEnd(one) && (ending ? (
                <div className="flex flex-wrap items-center gap-2">
                    <span className="text-sm">Its key stops at once, for good.</span>
                    <Button ref={confirm} variant="destructive" size="sm" disabled={busy} onClick={end}>{busy ? 'Ending…' : 'End it'}</Button>
                    <Button variant="ghost" size="sm" disabled={busy} onClick={keep}>Keep</Button>
                </div>
            ) : (
                <Button ref={button} variant="outline" size="sm" aria-label={`End ${one.name}`} onClick={() => setEnding(true)}>End</Button>
            ))}
        </li>
    );
}

function Make({ canDownload, days, onClose }: { canDownload: boolean; days: number[]; onClose: () => void }) {
    const form = useForm<{ name: string; scopes: string[]; days: string }>({ name: '', scopes: ['read'], days: String(days[0]) });
    const { data, setData, errors } = form;
    const name = useRef<HTMLInputElement>(null);
    const reentry = useReentry();
    const offered = SCOPES.filter((scope) => scope.name !== 'download' || canDownload);

    useEffect(() => name.current?.focus(), []);

    function send() {
        form.transform((typed) => ({ ...typed, days: Number(typed.days) }));
        form.post('/connections', {
            preserveScroll: 'errors',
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
            <div className="max-w-sm">
                <Field id="connection-name" label="Name" hint="What the software is, such as Accounting system. The Activity log says it with everything it does." error={errors.name}>
                    <Input id="connection-name" ref={name} value={data.name} maxLength={60} required {...wrong('connection-name', errors.name, true)} onChange={(e) => setData('name', e.target.value)} />
                </Field>
            </div>
            <fieldset aria-describedby={errors.scopes ? 'connection-scopes-error' : undefined}>
                <legend className="text-sm font-medium">What it can do</legend>
                <div className="mt-3 grid gap-3">
                    {offered.map((scope) => (
                        <div key={scope.name} className="flex items-start gap-2 text-sm">
                            <input type="checkbox" id={`scope-${scope.name}`} checked={data.scopes.includes(scope.name)} aria-describedby={`scope-${scope.name}-hint`} className="mt-0.5 size-4 shrink-0 accent-primary"
                                onChange={(e) => setData('scopes', e.target.checked ? [...data.scopes, scope.name] : data.scopes.filter((other) => other !== scope.name))} />
                            <div>
                                <label htmlFor={`scope-${scope.name}`}>{scope.label}</label>
                                <p id={`scope-${scope.name}-hint`} className="text-xs text-muted-foreground">{scope.hint}</p>
                            </div>
                        </div>
                    ))}
                </div>
                {errors.scopes && <div id="connection-scopes-error" className="mt-2"><FieldError message={errors.scopes} /></div>}
            </fieldset>
            <div className="max-w-xs">
                <Field id="connection-days" label="The key works for" hint="Make a new one before it ends." error={errors.days}>
                    <Select value={data.days} onValueChange={(value) => setData('days', value)}>
                        <SelectTrigger id="connection-days" className="w-full" {...wrong('connection-days', errors.days, true)}><SelectValue /></SelectTrigger>
                        <SelectContent>{days.map((one) => <SelectItem key={one} value={String(one)}>{lasting(one)}</SelectItem>)}</SelectContent>
                    </Select>
                </Field>
            </div>
            <FormButtons busy={form.processing} submitLabel="Make the key" busyLabel="Making the key…" onClose={onClose} />
            {reentry.dialog}
        </form>
    );
}
