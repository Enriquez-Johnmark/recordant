// The Scan to email page (W10.4, D-256), one of the company's settings: the
// address people and copiers send scans to, who may send to it, and the
// emails that wait for an admin's decision. Nothing an email says is here.
import { Head, router, useForm } from '@inertiajs/react';
import { Check, Copy, Plus } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { FlashStatus } from '@/components/flash-status';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { InPlace, useOneOpen } from '@/components/in-place';
import { useReentry } from '@/components/reentry-dialog';
import { SettingsTabs } from '@/components/settings-tabs';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { FormButtons } from '@/components/version-actions';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatTime } from '@/lib/format';
import { becameLine, filesIn, heldWhy, type Mail, type MailPage, removedOn, type Sender } from '@/lib/scan-mail';

const PAGE = '/scan-to-email';
const card = 'mt-6 rounded-lg border bg-card';
type People = MailPage['people'];

/** Where the focus goes when what had it is gone. */
const heading = () => document.querySelector<HTMLElement>('[data-senders]');

export default function Index({ page }: { page: MailPage }) {
    const { address, senders, people, messages, most } = page;
    const held = messages.filter((one) => one.state === 'held');
    const over = messages.filter((one) => one.state !== 'held');

    return (
        <CompanyLayout>
            <Head title="Scan to email" />
            <h1 className="text-2xl font-semibold tracking-tight">Company settings</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                Many copiers can send a scan by email. What an approved copier or person sends to the company’s address is checked for viruses and waits in someone’s Inbox.
            </p>
            <SettingsTabs current={PAGE} />
            <FlashStatus />
            {held.length > 0 && (
                <section aria-labelledby="held-title" className={card}>
                    <div className="p-5 sm:p-6">
                        <h2 id="held-title" className="text-base font-semibold">Held emails</h2>
                        <p className="mt-1 max-w-prose text-sm text-muted-foreground">Nothing of these is in an Inbox. Let in what you expect, such as the first scan of a new copier, and remove the rest.</p>
                    </div>
                    <ul className="divide-y border-t">{held.map((one) => <Held key={one.id} mail={one} people={people} />)}</ul>
                </section>
            )}
            <Address address={address} />
            <Senders senders={senders} people={people} most={most} />
            <section aria-labelledby="mail-title" className={card}>
                <h2 id="mail-title" className="p-5 text-base font-semibold sm:p-6">Emails of the last 30 days</h2>
                {over.length === 0
                    ? <p className="border-t p-5 text-sm text-muted-foreground sm:p-6">{held.length > 0 ? 'No others.' : 'None arrived.'}</p>
                    : (
                        <ul className="divide-y border-t">
                            {over.map((one) => (
                                <li key={one.id} className="px-5 py-3 text-sm sm:px-6">
                                    <p className="font-medium break-all">{one.from ?? 'An address that is not kept any more'}</p>
                                    <p className="mt-0.5 break-words">{becameLine(one)}</p>
                                    <p className="mt-0.5 text-muted-foreground">{formatTime(one.arrived_at)} · {filesIn(one.files)}</p>
                                </li>
                            ))}
                        </ul>
                    )}
            </section>
        </CompanyLayout>
    );
}

function Address({ address }: { address: string | null }) {
    const [asking, setAsking] = useState<'replace' | 'stop' | null>(null);
    const [busy, setBusy] = useState(false);
    const [copied, setCopied] = useState(false);
    const title = useRef<HTMLHeadingElement>(null);
    const confirm = useRef<HTMLButtonElement>(null);
    const reentry = useReentry();

    useEffect(() => {
        if (asking) confirm.current?.focus();
    }, [asking]);
    useEffect(() => {
        if (!copied) return undefined;
        const timer = setTimeout(() => setCopied(false), 2000);
        return () => clearTimeout(timer);
    }, [copied]);

    const close = () => {
        setAsking(null);
        requestAnimationFrame(() => title.current?.focus());
    };
    const options = { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false), onSuccess: close };
    const stop = () => router.delete(`${PAGE}/address`, options);
    const make = () => router.post(`${PAGE}/address`, {}, { ...options, onError: (refused) => reentry.askIfNeeded(refused, make) });

    async function copy() {
        await navigator.clipboard.writeText(address ?? '');
        setCopied(true);
    }

    return (
        <section aria-labelledby="address-title" className={`${card} p-5 sm:p-6`}>
            <h2 id="address-title" ref={title} tabIndex={-1} className="text-base font-semibold outline-none">The company’s address</h2>
            {address ? (
                <>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">Enter it on the copier as the address scans go to. It works for emails with up to 50 files and 40 MB in all.</p>
                    <div className="mt-4 flex flex-wrap items-center gap-2">
                        <code data-address className="min-w-0 rounded-md border bg-background px-3 py-2 font-mono text-sm break-all">{address}</code>
                        <Button type="button" variant="outline" onClick={copy}>
                            {copied ? <Check aria-hidden /> : <Copy aria-hidden />}
                            {copied ? 'Copied' : 'Copy'}
                        </Button>
                        <output aria-live="polite" className="sr-only">{copied ? 'Copied' : ''}</output>
                    </div>
                    {asking ? (
                        <div className="mt-4 text-sm">
                            <p className="max-w-prose">{asking === 'replace'
                                ? 'This address stops at once. Every copier and person that uses it needs the new one.'
                                : 'This address stops at once, for good. What was sent before stays.'}</p>
                            <div className="mt-2 flex flex-wrap gap-2">
                                <Button ref={confirm} variant="destructive" size="sm" disabled={busy} onClick={asking === 'replace' ? make : stop}>{asking === 'replace' ? 'Replace the address' : 'Stop the address'}</Button>
                                <Button variant="ghost" size="sm" disabled={busy} onClick={close}>Keep it</Button>
                            </div>
                        </div>
                    ) : (
                        <div className="mt-4 flex flex-wrap gap-2">
                            <Button variant="outline" size="sm" onClick={() => setAsking('replace')}>Replace</Button>
                            <Button variant="outline" size="sm" onClick={() => setAsking('stop')}>Stop</Button>
                        </div>
                    )}
                </>
            ) : (
                <>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">There is none, so nothing arrives by email. Make one, approve who may send to it, and enter it on the copier.</p>
                    <Button className="mt-4" disabled={busy} onClick={make}>Make an address</Button>
                </>
            )}
            {reentry.dialog}
        </section>
    );
}

function Senders({ senders, people, most }: { senders: Sender[]; people: People; most: number }) {
    const { open, toggle, close } = useOneOpen<'approve'>(heading);
    const full = senders.length >= most;

    return (
        <section aria-labelledby="senders-title" className={card}>
            <div className="flex flex-wrap items-center justify-between gap-3 p-5 sm:p-6">
                <div>
                    <h2 id="senders-title" data-senders tabIndex={-1} className="text-base font-semibold outline-none">Approved senders</h2>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">Their files are taken without asking. An email from anyone else is held here for an admin.</p>
                </div>
                {full
                    ? <p className="text-sm text-muted-foreground">There are {most}, the most there can be. Remove one to approve another.</p>
                    : open !== 'approve' && <Button aria-expanded={false} onClick={() => toggle('approve')}><Plus aria-hidden /> Approve a sender</Button>}
            </div>
            {open === 'approve' && (
                <div className="border-t px-5 pb-5 sm:px-6 sm:pb-6">
                    <InPlace title="Approve a sender" hint="The address a copier sends from is in its email settings." onClose={close}>
                        <Approve people={people} onClose={close} />
                    </InPlace>
                </div>
            )}
            {senders.length === 0
                ? <p className="border-t p-5 text-sm text-muted-foreground sm:p-6">None yet. Until you approve one, every email is held.</p>
                : <ul className="divide-y border-t">{senders.map((one) => <Row key={one.id} sender={one} />)}</ul>}
        </section>
    );
}

function Row({ sender }: { sender: Sender }) {
    const [busy, setBusy] = useState(false);

    function remove() {
        router.delete(`${PAGE}/senders/${sender.id}`, { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false), onSuccess: () => heading()?.focus() });
    }

    return (
        <li className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 px-5 py-3 text-sm sm:px-6">
            <div className="min-w-0 basis-60 grow">
                <p className="font-medium break-all">{sender.email}</p>
                <p className="mt-0.5 break-words text-muted-foreground">To the Inbox of {sender.to}</p>
                {!sender.works && <p className="mt-0.5">{sender.to} can’t use the Inbox now, so these emails are held. Remove this sender and approve it for someone else.</p>}
            </div>
            <Button variant="outline" size="sm" disabled={busy} aria-label={`Remove ${sender.email}`} onClick={remove}>Remove</Button>
        </li>
    );
}

/** Whose Inbox the files go to. */
function Whose({ id, people, value, error, onChange }: { id: string; people: People; value: string; error: string | undefined; onChange: (value: string) => void }) {
    return (
        <Field id={id} label="Whose Inbox" hint="They file what arrives." error={error}>
            <Select value={value} onValueChange={onChange}>
                <SelectTrigger id={id} className="w-full" {...wrong(id, error, true)}><SelectValue placeholder="Choose a person" /></SelectTrigger>
                <SelectContent>{people.map((one) => <SelectItem key={one.id} value={String(one.id)}>{one.name}</SelectItem>)}</SelectContent>
            </Select>
        </Field>
    );
}

function Approve({ people, onClose }: { people: People; onClose: () => void }) {
    const form = useForm({ email: '', user: '' });
    const { data, setData, errors } = form;
    const fields = useRef<HTMLFormElement>(null);
    const first = useRef<HTMLInputElement>(null);
    const goToFirstWrong = useFirstWrong(fields);

    useEffect(() => first.current?.focus(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((typed) => ({ email: typed.email, user: typed.user ? Number(typed.user) : null }));
        form.post(`${PAGE}/senders`, { preserveScroll: true, onSuccess: onClose, onError: goToFirstWrong });
    }

    return (
        <form ref={fields} onSubmit={submit} noValidate className="grid gap-5">
            <div className="grid gap-5 sm:grid-cols-2">
                <Field id="sender-email" label="Email address" hint="Such as copier@example.com." error={errors.email}>
                    <Input id="sender-email" ref={first} type="email" autoComplete="off" value={data.email} maxLength={254} required {...wrong('sender-email', errors.email, true)} onChange={(e) => setData('email', e.target.value)} />
                </Field>
                <Whose id="sender-user" people={people} value={data.user} error={errors.user} onChange={(value) => setData('user', value)} />
            </div>
            <FormButtons busy={form.processing} submitLabel="Approve" busyLabel="Approving…" onClose={onClose} />
        </form>
    );
}

function Held({ mail, people }: { mail: Mail; people: People }) {
    const { open, toggle, close } = useOneOpen<'let-in' | 'remove'>(heading);
    const [busy, setBusy] = useState(false);
    const confirm = useRef<HTMLButtonElement>(null);
    const from = mail.from ?? 'An unknown address';

    useEffect(() => {
        if (open === 'remove') confirm.current?.focus();
    }, [open]);

    function remove() {
        router.delete(`${PAGE}/messages/${mail.id}`, { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false), onSuccess: () => heading()?.focus() });
    }

    return (
        <li data-held className="px-5 py-4 text-sm sm:px-6">
            <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
                <div className="min-w-0 max-w-prose basis-72 grow">
                    <p className="flex flex-wrap items-center gap-x-3 gap-y-1">
                        <span className="font-medium break-all">{from}</span>
                        <StatusLabel tone="warn">Held</StatusLabel>
                    </p>
                    <p className="mt-1.5">{heldWhy(mail)}</p>
                    <p className="mt-0.5 text-muted-foreground">{formatTime(mail.arrived_at)} · {filesIn(mail.files)} · Removed on {removedOn(mail)} if nobody decides</p>
                </div>
                {open === null && (
                    <div className="flex flex-wrap gap-2">
                        <Button variant={mail.proven ? 'default' : 'outline'} size="sm" aria-expanded={false} aria-label={`Let in: ${from}`} onClick={() => toggle('let-in')}>Let in</Button>
                        <Button variant="outline" size="sm" aria-expanded={false} aria-label={`Remove: ${from}`} onClick={() => toggle('remove')}>Remove</Button>
                    </div>
                )}
            </div>
            {open === 'remove' && (
                <div className="mt-3">
                    <p>The email goes with its files, for good.</p>
                    <div className="mt-2 flex flex-wrap gap-2">
                        <Button ref={confirm} variant="destructive" size="sm" disabled={busy} onClick={remove}>{busy ? 'Removing…' : 'Remove the email'}</Button>
                        <Button variant="ghost" size="sm" disabled={busy} onClick={close}>Keep it</Button>
                    </div>
                </div>
            )}
            {open === 'let-in' && (
                <InPlace title="Let this email in" hint="Its files are checked for viruses first, like every other." onClose={close}>
                    <LetIn mail={mail} people={people} onClose={close} />
                </InPlace>
            )}
        </li>
    );
}

function LetIn({ mail, people, onClose }: { mail: Mail; people: People; onClose: () => void }) {
    const known = people.some((one) => one.id === mail.to_id) ? String(mail.to_id) : '';
    const form = useForm({ user: known, approve: false });
    const { data, setData, errors } = form;
    const fields = useRef<HTMLFormElement>(null);
    const goToFirstWrong = useFirstWrong(fields);
    // Someone approved already stays so, and one that is not proven can't be.
    const canApprove = mail.why === 'sender' && mail.proven;
    const id = `whose-${mail.id}`;

    useEffect(() => document.getElementById(id)?.focus(), [id]);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((typed) => ({ user: typed.user ? Number(typed.user) : null, approve: typed.approve }));
        form.post(`${PAGE}/messages/${mail.id}/let-in`, { preserveScroll: true, onSuccess: () => heading()?.focus(), onError: goToFirstWrong });
    }

    return (
        <form ref={fields} onSubmit={submit} noValidate className="grid gap-5">
            <div className="max-w-sm">
                <Whose id={id} people={people} value={data.user} error={errors.user} onChange={(value) => setData('user', value)} />
            </div>
            {canApprove && (
                <label className="flex items-start gap-2">
                    <input type="checkbox" checked={data.approve} className="mt-0.5 size-4 shrink-0 accent-primary" onChange={(e) => setData('approve', e.target.checked)} />
                    Approve this sender, so that their next emails go to the same Inbox without asking
                </label>
            )}
            {(errors.approve ?? form.errors['email' as keyof typeof errors]) && <FieldError message={errors.approve ?? form.errors['email' as keyof typeof errors]} />}
            <FormButtons busy={form.processing} submitLabel="Let in" busyLabel="Letting it in…" onClose={onClose} />
        </form>
    );
}
