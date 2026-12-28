// The Legal holds page (W11.2, D-235): a company's admins say what nobody may
// delete for now and why, put more on a hold, and release it. Releasing asks
// for the password when it was not typed in the last 10 minutes (W1.9).
import { Head, Link, useForm } from '@inertiajs/react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { Field, wrong } from '@/components/form-field';
import { type FolderToHold, ThingFields } from '@/components/hold-things';
import { InPlace, useOneOpen } from '@/components/in-place';
import { useProjectWord } from '@/components/project-parts';
import { useReentry } from '@/components/reentry-dialog';
import { SettingsTabs } from '@/components/settings-tabs';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { FormButtons } from '@/components/version-actions';
import CompanyLayout from '@/layouts/CompanyLayout';
import { type ChosenThing, type HeldItem, type Hold, holdLine, itemLine, REACHES } from '@/lib/holds';

type Props = {
    holds: Hold[];
    folders: FolderToHold[];
    /** The Document whose page asked for a new hold. */
    document: { id: string; name: string } | null;
};

const heading = () => document.querySelector<HTMLElement>('h1');
/** How many things of a hold are listed before "Show all". */
const FIRST = 8;

export default function Index({ holds, folders, document: about }: Props) {
    const { open, toggle, close } = useOneOpen<string>(heading);
    const [placing, setPlacing] = useState(about !== null);

    return (
        <CompanyLayout>
            <Head title="Legal holds" />
            <h1 tabIndex={-1} className="text-2xl font-semibold tracking-tight outline-none">Company settings</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                A legal hold keeps Documents from being deleted for good, for example during a court case or an audit. Nobody can delete them until an admin releases the hold. Only admins see that there is one.
            </p>
            <SettingsTabs current="/legal-holds" />
            <FlashStatus />

            {placing ? (
                <InPlace as="h2" title="Place a legal hold" hint={REACHES} onClose={() => setPlacing(false)}>
                    <PlaceForm folders={folders} about={about} onClose={() => { setPlacing(false); requestAnimationFrame(() => heading()?.focus()); }} />
                </InPlace>
            ) : <Button className="mt-6" onClick={() => setPlacing(true)}>Place a hold</Button>}

            <section aria-labelledby="holds-title" className="mt-6 rounded-lg border bg-card">
                <h2 id="holds-title" className="p-5 text-base font-semibold sm:p-6">Holds</h2>
                {holds.length === 0 ? (
                    <p className="border-t p-5 text-sm text-muted-foreground sm:p-6">There is no legal hold. What is in Trash can be deleted for good by an admin.</p>
                ) : (
                    <ul className="divide-y border-t">
                        {holds.map((hold) => (
                            <li key={hold.id} className="px-5 py-4 sm:px-6">
                                <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
                                    <div className="min-w-0 max-w-prose grow basis-72 text-sm">
                                        <h3 className="flex flex-wrap items-center gap-x-3 gap-y-1">
                                            <span className="min-w-0 font-medium break-words">{hold.name}</span>
                                            <StatusLabel tone={hold.released ? 'neutral' : 'warn'}>{hold.released ? 'Released' : 'In force'}</StatusLabel>
                                        </h3>
                                        <p className="mt-1.5 break-words whitespace-pre-line">{hold.reason}</p>
                                        <p className="mt-1.5 text-muted-foreground">{holdLine(hold)}</p>
                                        {hold.released && <p className="mt-0.5 break-words whitespace-pre-line text-muted-foreground">Why it was released: {hold.released.reason}</p>}
                                        <Things items={hold.items} />
                                    </div>
                                    {!hold.released && (
                                        <div className="flex gap-2">
                                            <Button variant="outline" size="sm" aria-label={`Put more on it: ${hold.name}`} aria-expanded={open === `more ${hold.id}`} onClick={() => toggle(`more ${hold.id}`)}>Put more on it</Button>
                                            <Button variant="ghost" size="sm" aria-label={`Release: ${hold.name}`} aria-expanded={open === `release ${hold.id}`} onClick={() => toggle(`release ${hold.id}`)}>Release</Button>
                                        </div>
                                    )}
                                </div>
                                {open === `more ${hold.id}` && !hold.released && (
                                    <InPlace as="h4" title="Put more on this hold" hint={REACHES} onClose={close}><MoreForm hold={hold} folders={folders} onClose={close} /></InPlace>
                                )}
                                {open === `release ${hold.id}` && !hold.released && (
                                    <InPlace as="h4" title={`Release “${hold.name}”?`} hint="What no other hold keeps can then be deleted for good again. A released hold can’t be put back; you would place a new one." onClose={close}>
                                        <ReleaseForm hold={hold} onClose={close} />
                                    </InPlace>
                                )}
                            </li>
                        ))}
                    </ul>
                )}
            </section>
        </CompanyLayout>
    );
}

/** What a hold was placed on; a long list is cut, and shown whole when asked. */
function Things({ items }: { items: HeldItem[] }) {
    const { one } = useProjectWord();
    const [all, setAll] = useState(false);
    const shown = all ? items : items.slice(0, FIRST);
    return (
        <>
            <ul aria-label="What is on it" className="mt-3 grid list-disc gap-1 pl-5 marker:text-border">
                {shown.map((item) => {
                    const line = itemLine(item, one);
                    return (
                        <li key={`${item.what} ${item.id}`} className="break-words">
                            {item.what === 'document' && item.name !== null ? <Link href={`/documents/${item.id}`} className="underline underline-offset-4">{line}</Link> : line}
                        </li>
                    );
                })}
            </ul>
            {items.length > FIRST && !all && <Button variant="link" size="sm" className="mt-2 h-auto p-0" onClick={() => setAll(true)}>Show all {items.length}</Button>}
        </>
    );
}

function PlaceForm({ folders, about, onClose }: { folders: FolderToHold[]; about: { id: string; name: string } | null; onClose: () => void }) {
    const first: ChosenThing = about ? { what: 'document', id: about.id } : { what: 'folder', id: '' };
    const form = useForm<{ name: string; reason: string } & ChosenThing>({ name: '', reason: '', ...first });
    const { data, setData, errors } = form;
    const start = useRef<HTMLInputElement>(null);
    useEffect(() => start.current?.focus(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/legal-holds', { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={submit} noValidate className="grid max-w-prose grid-cols-1 gap-5">
            <Field id="hold-name" label="Name" hint="Such as the case or audit it is for." error={errors.name}>
                <Input id="hold-name" ref={start} maxLength={120} autoComplete="off" value={data.name} {...wrong('hold-name', errors.name, true)} onChange={(event) => setData('name', event.target.value)} />
            </Field>
            <Field id="hold-reason" label="Reason" hint="The Activity log keeps it. Only admins read it." error={errors.reason}>
                <Textarea id="hold-reason" rows={2} maxLength={1000} value={data.reason} {...wrong('hold-reason', errors.reason, true)} onChange={(event) => setData('reason', event.target.value)} />
            </Field>
            {data.what === 'document' && about
                ? <p className="text-sm break-words"><span className="font-medium">What to keep:</span> {about.name}. You can put more on the hold afterwards.</p>
                : <ThingFields id="hold" chosen={{ what: data.what, id: data.id }} folders={folders} error={errors.id} onChange={(chosen) => { setData((now) => ({ ...now, ...chosen })); form.clearErrors('id'); }} />}
            <FormButtons busy={form.processing} submitLabel="Place the hold" busyLabel="Placing…" onClose={onClose} />
        </form>
    );
}

function MoreForm({ hold, folders, onClose }: { hold: Hold; folders: FolderToHold[]; onClose: () => void }) {
    const form = useForm<ChosenThing>({ what: 'folder', id: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/legal-holds/${hold.id}/items`, { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={submit} noValidate className="grid max-w-prose grid-cols-1 gap-5">
            <ThingFields id={`more-${hold.id}`} chosen={form.data} folders={folders} error={form.errors.id} onChange={(chosen) => { form.setData(chosen); form.clearErrors('id'); }} />
            <FormButtons busy={form.processing} submitLabel="Put on hold" busyLabel="Putting on hold…" onClose={onClose} />
        </form>
    );
}

function ReleaseForm({ hold, onClose }: { hold: Hold; onClose: () => void }) {
    const form = useForm({ reason: '' });
    const reentry = useReentry();
    const id = `release-${hold.id}`;
    const start = useRef<HTMLTextAreaElement>(null);
    useEffect(() => start.current?.focus(), []);

    function send() {
        form.post(`/legal-holds/${hold.id}/release`, {
            preserveScroll: true,
            onSuccess: onClose,
            onError: (refused) => reentry.askIfNeeded(refused, send),
        });
    }

    return (
        <form onSubmit={(event) => { event.preventDefault(); send(); }} noValidate className="grid max-w-prose grid-cols-1 gap-5">
            <Field id={id} label="Reason" hint="Such as that the case is closed. The Activity log keeps it." error={form.errors.reason}>
                <Textarea id={id} ref={start} rows={2} maxLength={1000} value={form.data.reason} {...wrong(id, form.errors.reason, true)} onChange={(event) => form.setData('reason', event.target.value)} />
            </Field>
            <FormButtons busy={form.processing} submitLabel="Release the hold" busyLabel="Releasing…" onClose={onClose} />
            {reentry.dialog}
        </form>
    );
}
