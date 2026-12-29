// The Connections page (W15.1, D-240): the other software that works in the
// company, each with a key of its own, in the name of whoever made it. An
// admin has it in Company settings and sees every one; someone else whose
// role may connect software sees their own. A key is shown once, right after
// it is made. Making one asks for the password when it was not typed in the
// last 10 minutes (W1.9).
import { Head, router, useForm } from '@inertiajs/react';
import { Check, Copy, KeyRound, Plus } from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useId, useRef, useState } from 'react';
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
import { answerLine, canBeTold, EVENTS, toldLine, toldNoMore } from '@/lib/webhooks';

type Props = {
    connections: Connection[];
    new_key: string | null;
    new_secret: string | null;
    /** Whether the list has everyone's. */
    everyones: boolean;
    can_download: boolean;
    days: number[];
    most: number;
    address: string;
};

/** Where the focus goes when a form closes: its button, unless what was made is there to be copied. */
function buttonOf(open: string | null): HTMLElement | null {
    const now = document.activeElement;
    if (now instanceof HTMLElement && now.hasAttribute('data-copy-now')) return now;
    return document.querySelector<HTMLElement>(open === 'new' ? '[data-new-connection]' : `[data-tell="${open}"]`);
}

export default function Index({ connections, new_key: newKey, new_secret: newSecret, everyones, can_download: canDownload, days, most, address }: Props) {
    const { open, toggle, close } = useOneOpen<string>(buttonOf);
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
            {newKey && (
                <CopyNow key={newKey} secret={newKey} title="Copy the key now" about="It is shown this once. Put it in the other software’s settings, and nowhere else: whoever has it can do what the connection can.">
                    The software sends its requests to <span className="break-all">{`${window.location.origin}${address}`}</span>
                </CopyNow>
            )}
            {newSecret && (
                <CopyNow key={newSecret} secret={newSecret} title="Copy the secret now" about="It is shown this once. The other software checks with it that a message is from Recordant.">
                    <a href="/api-reference#Messages" className="underline underline-offset-4">How it checks a message</a>
                </CopyNow>
            )}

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
                    : <ul className="divide-y border-t">{connections.map((one) => <Row key={one.id} one={one} telling={open === one.id} onTell={() => toggle(one.id)} onClose={close} />)}</ul>}
            </section>
        </CompanyLayout>
    );
}

/** The one time a key or a secret is there to be read. */
function CopyNow({ secret, title, about, children }: { secret: string; title: string; about: string; children: ReactNode }) {
    const [copied, setCopied] = useState(false);
    const heading = useRef<HTMLHeadingElement>(null);
    const id = useId();

    useEffect(() => heading.current?.focus(), []);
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
        <section aria-labelledby={id} className="mt-6 rounded-lg border border-warn/25 bg-warn-soft p-5 sm:p-6">
            <h2 id={id} ref={heading} data-copy-now tabIndex={-1} className="flex items-center gap-2 text-base font-semibold text-warn outline-none">
                <KeyRound className="size-4 shrink-0" aria-hidden /> {title}
            </h2>
            <p className="mt-1 max-w-prose text-sm text-warn">{about}</p>
            <div className="mt-4 flex flex-wrap items-center gap-2">
                <code data-new-key className="min-w-0 rounded-md border bg-card px-3 py-2 font-mono text-sm break-all text-foreground">{secret}</code>
                <Button type="button" variant="outline" onClick={copy}>
                    {copied ? <Check aria-hidden /> : <Copy aria-hidden />}
                    {copied ? 'Copied' : 'Copy'}
                </Button>
            </div>
            <p className="mt-3 text-sm text-warn">{children}</p>
            <output aria-live="polite" className="sr-only">{copied ? 'Copied' : ''}</output>
        </section>
    );
}

function Row({ one, telling, onTell, onClose }: { one: Connection; telling: boolean; onTell: () => void; onClose: () => void }) {
    const [ending, setEnding] = useState(false);
    const [busy, setBusy] = useState(false);
    const confirm = useRef<HTMLButtonElement>(null);
    const button = useRef<HTMLButtonElement>(null);
    const state = STATES[one.state];
    const told = toldLine(one);
    const answer = answerLine(one);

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
                {told && <p className="mt-1.5 break-words">{told}</p>}
                {answer && <p className={`mt-0.5 break-words ${one.failing_since || toldNoMore(one) ? 'text-warn' : 'text-muted-foreground'}`}>{answer}</p>}
            </div>
            {canEnd(one) && (ending ? (
                <div className="flex flex-wrap items-center gap-2">
                    <span className="text-sm">Its key stops at once, for good.</span>
                    <Button ref={confirm} variant="destructive" size="sm" disabled={busy} onClick={end}>{busy ? 'Ending…' : 'End it'}</Button>
                    <Button variant="ghost" size="sm" disabled={busy} onClick={keep}>Keep</Button>
                </div>
            ) : (
                <div className="flex flex-wrap items-center gap-2">
                    {canBeTold(one) && !telling && <Button data-tell={one.id} variant="outline" size="sm" aria-expanded={false} aria-label={`${told ? 'What it is told' : 'Tell it of changes'}: ${one.name}`} onClick={onTell}>{told ? 'What it is told' : 'Tell it of changes'}</Button>}
                    {told && !one.own && <Untell one={one} />}
                    <Button ref={button} variant="outline" size="sm" aria-label={`End ${one.name}`} onClick={() => setEnding(true)}>End</Button>
                </div>
            ))}
            {telling && canBeTold(one) && (
                <div className="basis-full">
                    <InPlace title={`What ${one.name} is told`} hint="Recordant sends the software a message when something happens that you can see. It says what happened and to which record by its id, never a title or a name." onClose={onClose}>
                        <Tell one={one} onClose={onClose} />
                    </InPlace>
                </div>
            )}
        </li>
    );
}

/** For an admin, who can stop what someone else's software is told. */
function Untell({ one, onDone }: { one: Connection; onDone?: () => void }) {
    const [busy, setBusy] = useState(false);

    function remove() {
        router.delete(`/connections/${one.id}/webhook`, { preserveScroll: true, onStart: () => setBusy(true), onSuccess: () => onDone?.(), onFinish: () => setBusy(false) });
    }

    return <Button type="button" variant="outline" size="sm" disabled={busy} aria-label={`Stop telling it: ${one.name}`} onClick={remove}>Stop telling it</Button>;
}

function Tell({ one, onClose }: { one: Connection; onClose: () => void }) {
    const form = useForm<{ url: string; events: string[] }>({ url: one.told_at ?? '', events: one.told_of?.split(',') ?? [] });
    const { data, setData, errors } = form;
    const url = useRef<HTMLInputElement>(null);
    const reentry = useReentry();
    const [busy, setBusy] = useState(false);

    useEffect(() => url.current?.focus(), []);

    function send() {
        form.post(`/connections/${one.id}/webhook`, {
            preserveScroll: 'errors',
            onSuccess: onClose,
            onError: (refused) => reentry.askIfNeeded(refused, send),
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send();
    }

    function ask(what: 'test' | 'secret') {
        router.post(`/connections/${one.id}/webhook/${what}`, {}, {
            preserveScroll: what === 'test' ? 'errors' : false,
            onStart: () => setBusy(true),
            onSuccess: onClose,
            onError: (refused) => reentry.askIfNeeded(refused, () => ask(what)),
            onFinish: () => setBusy(false),
        });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-5">
            <div className="max-w-lg">
                <Field id="webhook-url" label="Address the software listens on" hint="It starts with https:// and can be reached from the internet." error={errors.url}>
                    <Input id="webhook-url" ref={url} type="url" inputMode="url" autoComplete="off" value={data.url} maxLength={500} required {...wrong('webhook-url', errors.url, true)} onChange={(e) => setData('url', e.target.value)} />
                </Field>
            </div>
            <div className="grid gap-5 sm:grid-cols-2 lg:grid-cols-4">
                {EVENTS.map(({ about, events }) => (
                    <fieldset key={about} aria-describedby={errors.events ? 'webhook-events-error' : undefined}>
                        <legend className="text-sm font-medium">{about}</legend>
                        <div className="mt-3 grid gap-2.5">
                            {events.map((event) => (
                                <label key={event.name} className="flex items-start gap-2 text-sm">
                                    <input type="checkbox" checked={data.events.includes(event.name)} className="mt-0.5 size-4 shrink-0 accent-primary"
                                        onChange={(e) => setData('events', e.target.checked ? [...data.events, event.name] : data.events.filter((other) => other !== event.name))} />
                                    {event.label}
                                </label>
                            ))}
                        </div>
                    </fieldset>
                ))}
            </div>
            {errors.events && <div id="webhook-events-error"><FieldError message={errors.events} /></div>}
            <FormButtons busy={form.processing} submitLabel="Save" busyLabel="Saving…" onClose={onClose} />
            {one.told_at && (
                <div className="flex flex-wrap items-center gap-2 border-t pt-4">
                    <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => ask('test')}>Send a test</Button>
                    <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => ask('secret')}>Make a new secret</Button>
                    <Untell one={one} onDone={onClose} />
                </div>
            )}
            {reentry.dialog}
        </form>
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
