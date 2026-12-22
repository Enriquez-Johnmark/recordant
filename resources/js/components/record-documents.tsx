// The Documents on a Contact's or a Project's page (W6.4, D-113, D-180):
// those linked to it that the reader can open, newest first under each year,
// and a form to attach a file, which is filed directly once it is checked.
import { Link, router, usePoll } from '@inertiajs/react';
import { Paperclip } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { ListPages } from '@/components/record-list';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { Progress } from '@/components/ui/progress';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { type Arriving, arrived } from '@/lib/document-page';
import { standing, totalLine } from '@/lib/folder-list';
import { formatDay } from '@/lib/format';
import { type Attach, byYear, documentsUrl, firstPlace, type Place, placeProblems, type RecordDocument, type RecordDocuments as List, withType } from '@/lib/record-documents';
import { uploadFile, type UploadProgress } from '@/lib/uploader';

/** What a finished check changes on the page. */
const CHANGED = ['documents', 'arriving'];
const ALL = 'all';

export function RecordDocuments({ path, documents: list, attach, arriving }: {
    /** The address of the page. */
    path: string;
    documents: List;
    /** None for someone who can file nowhere. */
    attach: Attach | null;
    arriving: Arriving[];
}) {
    const [open, setOpen] = useState(false);
    const [sent, setSent] = useState<Arriving | null>(null);
    const button = useRef<HTMLButtonElement>(null);

    function close() {
        setOpen(false);
        button.current?.focus();
    }

    return (
        <section aria-labelledby="documents-title" className="min-w-0 rounded-lg border bg-card">
            <div className="flex flex-wrap items-start justify-between gap-3 p-5">
                <div className="min-w-0">
                    <h2 id="documents-title" className="text-base font-semibold">Documents</h2>
                    <p className="mt-1 text-sm text-muted-foreground tabular-nums">
                        {list.total > 0 ? `${totalLine(list.total, list.document_type !== null)}, newest first.` : <>None yet. {attach && 'Attach a file, or add a link on a Document’s own page.'}</>}
                    </p>
                </div>
                {attach && <Button ref={button} variant="outline" size="sm" aria-expanded={open} onClick={() => setOpen(!open)}><Paperclip aria-hidden /> Attach a file</Button>}
            </div>

            {open && attach && (
                <section aria-label="Attach a file" className="border-t p-5">
                    <AttachForm path={path} attach={attach} onClose={close} onSent={(file) => {
                        setSent(file);
                        close();
                    }} />
                </section>
            )}
            <OnTheWay arriving={arriving} sent={sent} />

            {list.types.length > 1 && (
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 border-t px-5 py-3">
                    <Label htmlFor="documents-type">Show</Label>
                    <Select value={list.document_type ?? ALL} onValueChange={(type) => router.get(documentsUrl(path, { type: type === ALL ? null : type }), {}, { only: ['documents'], preserveState: true, preserveScroll: true, replace: true })}>
                        <SelectTrigger id="documents-type" size="sm" className="w-full min-w-0 sm:w-72"><SelectValue /></SelectTrigger>
                        <SelectContent>
                            <SelectItem value={ALL}>Every type</SelectItem>
                            {list.types.map((type) => <SelectItem key={type.id} value={type.id}>{type.name} ({type.documents})</SelectItem>)}
                        </SelectContent>
                    </Select>
                </div>
            )}
            {byYear(list.documents).map(({ year, documents }) => (
                <div key={year} className="border-t">
                    <h3 id={`year-${year}`} className="bg-muted/50 px-5 py-1.5 text-xs font-medium text-muted-foreground tabular-nums">{year}</h3>
                    <ul aria-labelledby={`year-${year}`} className="divide-y border-t">
                        {documents.map((document) => <Row key={document.id} document={document} />)}
                    </ul>
                </div>
            ))}
            <ListPages page={list.page} perPage={list.per_page} shown={list.documents.length} total={list.total} url={(page) => documentsUrl(path, { type: list.document_type, page })} />
        </section>
    );
}

function Row({ document }: { document: RecordDocument }) {
    const { label, draft } = standing(document);
    return (
        <li className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2 px-5 py-3 text-sm">
            <div className="min-w-0 basis-64 grow">
                <Link href={`/documents/${document.id}`} className="rounded-sm font-medium break-words text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{document.title}</Link>
                <p className="mt-0.5 break-words text-muted-foreground">{[document.type_name, document.reference].filter(Boolean).join(' · ')}</p>
                <p className="mt-0.5 text-xs break-words text-muted-foreground">{document.link_types} · in {document.folder}</p>
            </div>
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <span className="text-muted-foreground tabular-nums">{!document.document_date && 'Filed '}{formatDay(document.day)}</span>
                {document.expired && <StatusLabel tone="warn">Expired</StatusLabel>}
                <StatusLabel tone={document.official ? 'ok' : 'neutral'}>{label}</StatusLabel>
                {draft && <span className="text-xs text-muted-foreground">{draft}</span>}
            </div>
        </li>
    );
}

function AttachForm({ path, attach, onClose, onSent }: { path: string; attach: Attach; onClose: () => void; onSent: (file: Arriving) => void }) {
    const [place, setPlace] = useState(() => firstPlace(attach));
    const [file, setFile] = useState<File | null>(null);
    const [problems, setProblems] = useState<ReturnType<typeof placeProblems>>({});
    const [progress, setProgress] = useState<UploadProgress | null>(null);
    const [busy, setBusy] = useState(false);
    const [failure, setFailure] = useState<string | null>(null);
    const input = useRef<HTMLInputElement>(null);
    const form = useRef<HTMLFormElement>(null);
    const toFirstWrong = useFirstWrong(form);
    useEffect(() => input.current?.focus(), []);

    function change(next: Place) {
        setPlace(next);
        setProblems({});
    }

    async function submit(event: FormEvent) {
        event.preventDefault();
        const missing = placeProblems(file, place);
        setProblems(missing);
        if (!file || Object.keys(missing).length > 0) {
            toFirstWrong();
            return;
        }
        setBusy(true);
        setFailure(null);
        try {
            const id = await uploadFile(file, setProgress, new AbortController().signal, { url: `${path}/files`, more: place });
            // After the page is up to date: a small file may be filed already.
            router.reload({ only: CHANGED, onFinish: () => onSent({ id, filename: file.name, status: 'quarantined', reject_reason: null }) });
        } catch (error) {
            setFailure(error instanceof Error ? error.message : 'The upload failed.');
            setBusy(false);
        }
    }

    const percent = progress ? Math.round((progress.loaded / Math.max(progress.total, 1)) * 100) : 0;
    const chosen = attach.document_types.find((type) => type.id === place.document_type);
    const choice = (name: keyof Place, label: string, hint: string | undefined, options: { id: string; text: string }[], onChoose: (id: string) => void) => (
        <Field id={`attach-${name}`} label={label} error={problems[name]} hint={hint}>
            <Select value={place[name]} disabled={busy} onValueChange={onChoose}>
                <SelectTrigger id={`attach-${name}`} className="w-full min-w-0" {...wrong(`attach-${name}`, problems[name], hint !== undefined)}><SelectValue placeholder="Choose one" /></SelectTrigger>
                <SelectContent>{options.map(({ id, text }) => <SelectItem key={id} value={id}>{text}</SelectItem>)}</SelectContent>
            </Select>
        </Field>
    );

    return (
        <form ref={form} onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <Field id="attach-file" label="File" error={problems.file}>
                <input ref={input} id="attach-file" type="file" disabled={busy} onChange={(event) => {
                    setFile(event.target.files?.[0] ?? null);
                    setProblems({});
                }} {...wrong('attach-file', problems.file)}
                    className="w-full min-w-0 rounded-md border bg-background text-sm file:mr-3 file:border-0 file:border-r file:border-solid file:border-input file:bg-muted file:px-3 file:py-2 file:text-sm file:font-medium focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring aria-invalid:border-destructive" />
            </Field>
            {choice('document_type', 'Document type', chosen && `Filed as ${chosen.file_as === 'draft' ? 'a Draft' : 'Official'}.`, attach.document_types.map(({ id, name }) => ({ id, text: name })), (id) => change(withType(place, id, attach)))}
            {choice('link_type', 'How it belongs', attach.link_types.length === 0 ? 'No Link type is for this. A company admin can add one.' : undefined, attach.link_types.map(({ id, name }) => ({ id, text: name })), (id) => change({ ...place, link_type: id }))}
            {choice('folder', 'Folder', undefined, attach.folders.map(({ id, path: text }) => ({ id, text })), (id) => change({ ...place, folder: id }))}
            <p className="text-xs text-muted-foreground">It is filed under its file name after a security check. Fill in its details on its own page.</p>
            {(busy || failure) && (
                <div aria-live="polite" className="grid gap-2 text-sm">
                    <Progress value={percent} aria-label={`Uploading ${file?.name ?? ''}`} />
                    {failure && <p className="text-destructive">{failure} Press Attach to try again.</p>}
                </div>
            )}
            <div className="flex flex-wrap gap-2">
                <Button type="submit" disabled={busy}>{busy ? 'Attaching…' : 'Attach'}</Button>
                <Button type="button" variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button>
            </div>
        </form>
    );
}

/** The person's own files that are being checked, refused, or wait in the Inbox. */
function OnTheWay({ arriving, sent }: { arriving: Arriving[]; sent: Arriving | null }) {
    const checking = arriving.some((file) => file.status === 'quarantined');
    const { start, stop } = usePoll(2000, { only: CHANGED }, { autoStart: false });
    const before = useRef(arriving);
    const [filed, setFiled] = useState<string[]>([]);

    useEffect(() => {
        if (checking) start();
        else stop();
        return stop;
    }, [checking, start, stop]);

    useEffect(() => {
        const names = arrived(before.current, arriving);
        before.current = arriving;
        if (names.length > 0) setFiled(names);
    }, [arriving]);

    useEffect(() => {
        if (sent && arrived([sent], before.current).length > 0) setFiled([sent.filename]);
    }, [sent]);

    return (
        <div aria-live="polite" className="empty:hidden">
            {arriving.map((file) => (
                <div key={file.id} className="border-t px-5 py-3 text-sm">
                    <p className="break-words">{file.filename}</p>
                    {file.status === 'quarantined' && <p className="mt-0.5 text-muted-foreground">Security check. It is filed when that is done.</p>}
                    {file.status === 'rejected' && <p className="mt-0.5 text-destructive">Not filed. {file.reject_reason}</p>}
                    {file.status === 'inbox' && <p className="mt-0.5 text-muted-foreground">It could not be filed here any more, so it waits in <Link href={`/inbox?item=${file.id}`} className="text-primary underline underline-offset-4">your Inbox</Link>.</p>}
                </div>
            ))}
            {filed.length > 0 && !checking && <p className="border-t px-5 py-3 text-sm break-words text-ok">{filed.join(', ')} was filed.</p>}
        </div>
    );
}
