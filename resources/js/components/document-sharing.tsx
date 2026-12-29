// The share links of a Document (W12.1, D-248), on its page: those its viewer
// may know of, and a form for whoever may make one. The address of a new one
// is shown above, once.
import { router, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { FieldError } from '@/components/field-error';
import { InPlace } from '@/components/in-place';
import { useReentry } from '@/components/reentry-dialog';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { FormButtons } from '@/components/version-actions';
import { givesLine, lasting, openedLine, type ShareLink, type Sharing, stateLine, stoppedWhy } from '@/lib/sharing';

type Props = {
    document: string;
    sharing: Sharing;
    /** The Official Version, the only one that can be shared. */
    official: number | null;
    open: boolean;
    onToggle: () => void;
    onClose: () => void;
};

export function DocumentSharing({ document: about, sharing, official, open, onToggle, onClose }: Props) {
    const { links, may, days } = sharing;
    const flash = usePage().flash as { shared?: unknown } | undefined;
    const said = typeof flash?.shared === 'string' ? flash.shared : null;
    const list = useRef<HTMLDivElement>(null);
    // The link that was ended is gone, and its button with it.
    const ended = () => list.current?.focus();

    return (
        <div ref={list} tabIndex={-1} className="outline-none">
            {links.length > 0 ? (
                <ul className="mt-2 divide-y">
                    {links.map((link) => <Row key={link.id} about={about} link={link} onEnded={ended} />)}
                </ul>
            ) : (
                <p className="mt-1 text-sm text-muted-foreground">
                    {official === null ? 'Only an Official Version can be shared, and there is none now.' : 'With nobody. A link lets someone without an account open the Official Version.'}
                </p>
            )}
            <output aria-live="polite" className="block">{said && <p className="mt-2 text-sm text-ok">{said}</p>}</output>
            {may && official !== null && <Button variant="outline" size="sm" className="mt-4" aria-expanded={open} onClick={onToggle}>Make a share link</Button>}
            {may && official !== null && open && (
                <InPlace as="h3" title={`Share v${official} outside`} hint="Whoever has the link can open it, with no account. They see the Document’s title, the file’s name, your name and the company’s." onClose={onClose}>
                    <Make about={about} version={official} days={days} onClose={onClose} />
                </InPlace>
            )}
        </div>
    );
}

function Row({ about, link, onEnded }: { about: string; link: ShareLink; onEnded: () => void }) {
    const [ending, setEnding] = useState(false);
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string>();
    const confirm = useRef<HTMLButtonElement>(null);
    const button = useRef<HTMLButtonElement>(null);
    const why = stoppedWhy(link);

    useEffect(() => {
        if (ending) confirm.current?.focus();
    }, [ending]);

    const end = () => router.delete(`/documents/${about}/share-links/${link.id}`, {
        preserveScroll: true,
        onStart: () => { setBusy(true); setProblem(undefined); },
        onFinish: () => setBusy(false),
        onSuccess: onEnded,
        onError: () => setProblem('It was not ended. Try again.'),
    });
    const keep = () => {
        setEnding(false);
        requestAnimationFrame(() => button.current?.focus());
    };

    return (
        <li className="py-3 text-sm first:pt-1">
            <p className="font-medium break-words">{link.for_whom}</p>
            <p className="mt-0.5 text-muted-foreground">{givesLine(link)}</p>
            <div className="mt-1.5"><StatusLabel tone={link.state === 'works' ? 'ok' : 'neutral'}>{stateLine(link)}</StatusLabel></div>
            {why && <p className="mt-1.5 text-muted-foreground">{why}</p>}
            <p className="mt-1.5 text-xs text-muted-foreground">{openedLine(link)}{link.by && `. Made by ${link.by}`}</p>
            {ending ? (
                <div className="mt-2">
                    <p>It opens nothing from then on, and can’t be brought back.</p>
                    <div className="mt-2 flex flex-wrap gap-2">
                        <Button ref={confirm} variant="destructive" size="sm" disabled={busy} onClick={end}>{busy ? 'Ending…' : 'End the link'}</Button>
                        <Button variant="ghost" size="sm" disabled={busy} onClick={keep}>Keep it</Button>
                    </div>
                </div>
            ) : (
                <Button ref={button} variant="link" size="sm" className="mt-1 h-auto p-0" aria-label={`End the link for ${link.for_whom}`} onClick={() => setEnding(true)}>End the link</Button>
            )}
            {problem && <div className="mt-2"><FieldError message={problem} /></div>}
        </li>
    );
}

function Make({ about, version, days, onClose }: { about: string; version: number; days: number[]; onClose: () => void }) {
    // The second is the usual one.
    const form = useForm({ for_whom: '', days: String(days[1] ?? days[0]), download: false, password: '' });
    const { data, setData } = form;
    // The server also speaks of the Version, which is no field here.
    const errors = form.errors as Partial<Record<keyof typeof data | 'version', string>>;
    const fields = useRef<HTMLFormElement>(null);
    const first = useRef<HTMLInputElement>(null);
    const goToFirstWrong = useFirstWrong(fields);
    const reentry = useReentry();

    useEffect(() => first.current?.focus(), []);

    function send() {
        form.transform((typed) => ({ ...typed, version, days: Number(typed.days), password: typed.password || null }));
        form.post(`/documents/${about}/share-links`, {
            preserveScroll: 'errors',
            onSuccess: onClose,
            onError: (refused) => { if (!reentry.askIfNeeded(refused, send)) goToFirstWrong(); },
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send();
    }

    return (
        <form ref={fields} onSubmit={submit} noValidate className="grid gap-5">
            {errors.version && <FieldError message={errors.version} />}
            <Field id="share-for" label="Who it is for" hint="Such as Atty. Reyes or BPI Makati. The Activity log says it each time the link is opened; they don’t see it." error={errors.for_whom}>
                <Input id="share-for" ref={first} value={data.for_whom} maxLength={100} required autoComplete="off" {...wrong('share-for', errors.for_whom, true)} onChange={(e) => setData('for_whom', e.target.value)} />
            </Field>
            <Field id="share-days" label="It works for" error={errors.days}>
                <Select value={data.days} onValueChange={(value) => setData('days', value)}>
                    <SelectTrigger id="share-days" className="w-full" {...wrong('share-days', errors.days)}><SelectValue /></SelectTrigger>
                    <SelectContent>{days.map((one) => <SelectItem key={one} value={String(one)}>{lasting(one)}</SelectItem>)}</SelectContent>
                </Select>
            </Field>
            <div className="flex items-start gap-2 text-sm">
                <input type="checkbox" id="share-download" checked={data.download} aria-invalid={errors.download ? true : undefined} aria-describedby="share-download-note" className="mt-0.5 size-4 shrink-0 accent-primary" onChange={(e) => setData('download', e.target.checked)} />
                <div>
                    <label htmlFor="share-download">They can download the file</label>
                    <div id="share-download-note">
                        {errors.download ? <FieldError message={errors.download} /> : <p className="text-xs text-muted-foreground">Without it they see its pages. Nothing stops them from taking a picture of those.</p>}
                    </div>
                </div>
            </div>
            <Field id="share-password" label="Password (optional)" hint="At least 8 characters. Tell it to them another way than the link, such as by phone. We can’t show it again." error={errors.password}>
                <Input id="share-password" type="text" value={data.password} maxLength={64} autoComplete="off" spellCheck={false} {...wrong('share-password', errors.password, true)} onChange={(e) => setData('password', e.target.value)} />
            </Field>
            <FormButtons busy={form.processing} submitLabel="Make the link" busyLabel="Making the link…" onClose={onClose} />
            {reentry.dialog}
        </form>
    );
}
