// The links someone made through which people outside send files (W12.3,
// D-254). An admin sees everyone's. The address of a new one is shown once.
import { Head, Link, router, useForm } from '@inertiajs/react';
import { ArrowLeft, Link2 } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { CopyNow } from '@/components/copy-now';
import { FieldError } from '@/components/field-error';
import { FlashStatus } from '@/components/flash-status';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { InPlace, useOneOpen } from '@/components/in-place';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { FormButtons } from '@/components/version-actions';
import CompanyLayout from '@/layouts/CompanyLayout';
import { lasting } from '@/lib/sharing';
import { cameLine, filesOf, type LinksPage, standsLine, type UploadLink } from '@/lib/upload-links';

const heading = () => document.querySelector<HTMLElement>('h1');

/** The second of each is the usual one. */
const usual = (choices: number[]) => String(choices[1] ?? choices[0]);

type Props = { page: LinksPage; /** An admin sees everyone's. */ everyone: boolean; new_link: string | null };

export default function Index({ page, everyone, new_link: newLink }: Props) {
    const { open, toggle, close } = useOneOpen<'make'>(heading);
    const { links, may } = page;

    return (
        <CompanyLayout>
            <Head title="Upload links" />
            <Link href="/inbox" className="inline-flex min-h-9 items-center gap-1.5 text-sm text-primary underline underline-offset-4"><ArrowLeft className="size-4" aria-hidden /> Inbox</Link>
            <h1 tabIndex={-1} className="mt-2 text-2xl font-semibold tracking-tight outline-none">Upload links</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                Someone outside the company opens the link and sends you files, without an account. What they send is checked and waits in your Inbox. A link works once, for one person.
            </p>
            <FlashStatus />
            {newLink && (
                <CopyNow key={newLink} secret={newLink} icon={Link2} title="Copy the link now" about="We keep no copy, so this is the only time you can see it. Send it to the person yourself, and to nobody else.">
                    Whoever opens it first and sends a file is the one who can use it.
                </CopyNow>
            )}
            {may && <Button className="mt-6" aria-expanded={open === 'make'} onClick={() => toggle('make')}>Make an upload link</Button>}
            {may && open === 'make' && (
                <InPlace as="h2" title="New upload link" hint="They see your name, the company’s and what you ask for. Nothing else of the company." onClose={close}>
                    <Make page={page} onClose={close} />
                </InPlace>
            )}

            <section aria-labelledby="links-title" className="mt-6 rounded-lg border bg-card">
                <h2 id="links-title" className="p-5 text-base font-semibold sm:p-6">{everyone ? 'Everyone’s links' : 'Your links'}</h2>
                {links.length === 0 ? (
                    <p className="border-t p-5 text-sm text-muted-foreground sm:p-6">
                        {may ? 'None in the last 30 days.' : 'Your company doesn’t use upload links. An admin can turn them on in Company settings.'}
                    </p>
                ) : (
                    <ul className="divide-y border-t">
                        {links.map((link) => <Row key={link.id} link={link} everyone={everyone} />)}
                    </ul>
                )}
            </section>
        </CompanyLayout>
    );
}

function Row({ link, everyone }: { link: UploadLink; everyone: boolean }) {
    const [ending, setEnding] = useState(false);
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string>();
    const confirm = useRef<HTMLButtonElement>(null);
    const button = useRef<HTMLButtonElement>(null);
    const ends = link.state === 'works' || link.state === 'stopped';
    const name = link.for_whom ?? 'Someone outside';

    useEffect(() => {
        if (ending) confirm.current?.focus();
    }, [ending]);

    const end = () => router.delete(`/upload-links/${link.id}`, {
        preserveScroll: true,
        onStart: () => { setBusy(true); setProblem(undefined); },
        onFinish: () => setBusy(false),
        onSuccess: () => { setEnding(false); heading()?.focus(); },
        onError: () => setProblem('It was not ended. Try again.'),
    });
    const keep = () => {
        setEnding(false);
        requestAnimationFrame(() => button.current?.focus());
    };

    return (
        <li className="flex flex-wrap items-start justify-between gap-x-6 gap-y-2 px-5 py-4 text-sm sm:px-6">
            <div className="min-w-0 basis-60 grow">
                <p className="font-medium break-words">{name}</p>
                {link.needed && <p className="mt-0.5 break-words">Asked for: {link.needed}</p>}
                <p className="mt-0.5 text-muted-foreground">{cameLine(link)}{everyone && link.by && `. Made by ${link.by}`}</p>
                {link.state === 'stopped' && <p className="mt-0.5 text-muted-foreground">{link.by ?? 'Whoever made it'} can’t have upload links now.</p>}
            </div>
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
                <StatusLabel tone={link.state === 'works' ? 'ok' : 'neutral'}>{standsLine(link)}</StatusLabel>
                {ends && !ending && <Button ref={button} variant="outline" size="sm" aria-label={`End the link for ${name}`} onClick={() => setEnding(true)}>End</Button>}
            </div>
            {ending && (
                <div className="basis-full">
                    <p>It takes no file from then on, and can’t be brought back. What was sent stays.</p>
                    <div className="mt-2 flex flex-wrap gap-2">
                        <Button ref={confirm} variant="destructive" size="sm" disabled={busy} onClick={end}>{busy ? 'Ending…' : 'End the link'}</Button>
                        <Button variant="ghost" size="sm" disabled={busy} onClick={keep}>Keep it</Button>
                    </div>
                </div>
            )}
            {problem && <div className="basis-full"><FieldError message={problem} /></div>}
        </li>
    );
}

function Make({ page, onClose }: { page: LinksPage; onClose: () => void }) {
    const form = useForm({ for_whom: '', needed: '', files: usual(page.files), megabytes: usual(page.megabytes), days: usual(page.days) });
    const { data, setData, errors } = form;
    const fields = useRef<HTMLFormElement>(null);
    const first = useRef<HTMLInputElement>(null);
    const goToFirstWrong = useFirstWrong(fields);

    useEffect(() => first.current?.focus(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((typed) => ({ ...typed, files: Number(typed.files), megabytes: Number(typed.megabytes), days: Number(typed.days) }));
        form.post('/upload-links', { onSuccess: onClose, onError: goToFirstWrong });
    }

    const choose = (id: 'files' | 'megabytes' | 'days', label: string, choices: number[], said: (one: number) => string) => (
        <Field id={`link-${id}`} label={label} error={errors[id]}>
            <Select value={data[id]} onValueChange={(value) => setData(id, value)}>
                <SelectTrigger id={`link-${id}`} className="w-full" {...wrong(`link-${id}`, errors[id])}><SelectValue /></SelectTrigger>
                <SelectContent>{choices.map((one) => <SelectItem key={one} value={String(one)}>{said(one)}</SelectItem>)}</SelectContent>
            </Select>
        </Field>
    );

    return (
        <form ref={fields} onSubmit={submit} noValidate className="grid gap-5">
            <Field id="link-for" label="Who it is for" hint="Such as Ana Reyes, or Reyes Trading. It is the name on what they send. They don’t see it." error={errors.for_whom}>
                <Input id="link-for" ref={first} value={data.for_whom} maxLength={100} required autoComplete="off" {...wrong('link-for', errors.for_whom, true)} onChange={(e) => setData('for_whom', e.target.value)} />
            </Field>
            <Field id="link-needed" label="What they should send" hint="They read this on the page, such as “Bank statements for October”." error={errors.needed}>
                <Input id="link-needed" value={data.needed} maxLength={200} required autoComplete="off" {...wrong('link-needed', errors.needed, true)} onChange={(e) => setData('needed', e.target.value)} />
            </Field>
            <div className="grid gap-5 sm:grid-cols-3">
                {choose('files', 'At most', page.files, filesOf)}
                {choose('megabytes', 'Each up to', page.megabytes, (one) => `${one} MB`)}
                {choose('days', 'It works for', page.days, lasting)}
            </div>
            <FormButtons busy={form.processing} submitLabel="Make the link" busyLabel="Making the link…" onClose={onClose} />
        </form>
    );
}
