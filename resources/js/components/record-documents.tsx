// The Documents on a Contact's or a Project's page (W6.4, D-113, D-180):
// those linked to it that the reader can open, newest first under each year,
// and a form to attach a file, which is filed directly once it is checked.
import { Link, router, usePage } from '@inertiajs/react';
import { FileText, Paperclip } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { ListPages } from '@/components/record-list';
import { StatusLabel } from '@/components/status-label';
import { UploadRow, useUploadsHere } from '@/components/upload-row';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { useAsking } from '@/lib/asking';
import { type Arriving, arrived } from '@/lib/document-page';
import { standing, totalLine } from '@/lib/folder-list';
import { formatDay } from '@/lib/format';
import { type OpenRequest, wanted } from '@/lib/requests';
import { type Attach, byYear, documentsUrl, firstPlace, type Place, placeProblems, type RecordDocument, type RecordDocuments as List, withType } from '@/lib/record-documents';
import { startUpload, stopUpload, type Upload } from '@/lib/uploads';
import type { SharedProps } from '@/types';

/** What a finished check changes on the page. */
const CHANGED = ['documents', 'arriving', 'requests', 'checklist'];
const ALL = 'all';

export function RecordDocuments({ path, templates, documents: list, attach, arriving, answering, onAnswered }: {
    /** The address of the page. */
    path: string;
    /** The templates, for this Contact or Project (W14.10). */
    templates: string;
    documents: List;
    /** None for someone who can file nowhere. */
    attach: Attach | null;
    arriving: Arriving[];
    /** The request that a file is attached for (W10.3): its form is open. */
    answering: OpenRequest | null;
    onAnswered: () => void;
}) {
    const { can } = usePage<SharedProps>().props.auth;
    const [open, setOpen] = useState(false);
    const [sent, setSent] = useState<Arriving | null>(null);
    /** The upload the open form has started, which it shows itself. */
    const [own, setOwn] = useState<string | null>(null);
    const button = useRef<HTMLButtonElement>(null);
    const sending = useUploadsHere(path, CHANGED, ({ key, id, name }) => {
        if (id) setSent({ id, filename: name, status: 'quarantined', reject_reason: null, slow: false });
        if (key === own) close();
    });

    function close() {
        setOpen(false);
        setOwn(null);
        onAnswered();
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
                {attach && (
                    <div className="flex flex-wrap gap-2">
                        {can.download && <Button asChild variant="outline" size="sm"><Link href={templates}><FileText aria-hidden /> From a template</Link></Button>}
                        <Button ref={button} variant="outline" size="sm" aria-expanded={open || answering !== null} onClick={() => {
                            setOpen(!open && answering === null);
                            setOwn(null);
                            onAnswered();
                        }}><Paperclip aria-hidden /> Attach a file</Button>
                    </div>
                )}
            </div>

            {(open || answering) && attach && (
                <section aria-label="Attach a file" className="border-t p-5">
                    <AttachForm key={answering?.id} path={path} attach={attach} request={answering} upload={sending.find(({ key }) => key === own) ?? null} onClose={close} onStart={setOwn} />
                </section>
            )}
            <OnTheWay sending={sending.filter(({ key }) => key !== own)} arriving={arriving} sent={sent} />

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

function AttachForm({ path, attach, request, upload, onClose, onStart }: { path: string; attach: Attach; request: OpenRequest | null; upload: Upload | null; onClose: () => void; onStart: (key: string) => void }) {
    const [place, setPlace] = useState(() => (request ? withType(firstPlace(attach), request.type_id, attach) : firstPlace(attach)));
    const [file, setFile] = useState<File | null>(null);
    const [problems, setProblems] = useState<ReturnType<typeof placeProblems>>({});
    const busy = upload !== null && upload.state !== 'failed';
    const input = useRef<HTMLInputElement>(null);
    const form = useRef<HTMLFormElement>(null);
    const toFirstWrong = useFirstWrong(form);
    useEffect(() => input.current?.focus(), []);

    function change(next: Place) {
        setPlace(next);
        setProblems({});
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        const missing = placeProblems(file, place);
        setProblems(missing);
        if (!file || Object.keys(missing).length > 0) {
            toFirstWrong();
            return;
        }
        const key = startUpload(file, path, { url: `${path}/files`, more: request ? { ...place, request: request.id } : place });
        // One that failed, for another place or another file.
        if (upload && upload.key !== key) stopUpload(upload.key);
        onStart(key);
    }

    const chosen = attach.document_types.find((type) => type.id === place.document_type);
    const choice = (name: keyof Place, label: string, hint: string | undefined, options: { id: string; text: string }[], onChoose: (id: string) => void) => (
        <Field id={`attach-${name}`} label={label} error={problems[name]} hint={hint}>
            <Select value={place[name]} disabled={busy || (name === 'document_type' && request !== null)} onValueChange={onChoose}>
                <SelectTrigger id={`attach-${name}`} className="w-full min-w-0" {...wrong(`attach-${name}`, problems[name], hint !== undefined)}><SelectValue placeholder="Choose one" /></SelectTrigger>
                <SelectContent>{options.map(({ id, text }) => <SelectItem key={id} value={id}>{text}</SelectItem>)}</SelectContent>
            </Select>
        </Field>
    );

    return (
        <form ref={form} onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            {request && <p className="text-sm">For the request: <strong className="font-medium break-words">{wanted(request)}</strong></p>}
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
            <div aria-live="polite" className="empty:hidden">{upload && <UploadRow upload={upload} />}</div>
            <div className="flex flex-wrap gap-2">
                <Button type="submit" disabled={busy}>{busy ? 'Attaching…' : 'Attach'}</Button>
                <Button type="button" variant="ghost" disabled={busy} onClick={() => {
                    if (upload) stopUpload(upload.key);
                    onClose();
                }}>Cancel</Button>
            </div>
        </form>
    );
}

/** The person's own files that are being checked, refused, or wait in the Inbox. */
function OnTheWay({ sending, arriving, sent }: { sending: Upload[]; arriving: Arriving[]; sent: Arriving | null }) {
    const checking = arriving.some((file) => file.status === 'quarantined');
    const { start, stop } = useAsking(2000, CHANGED);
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
            {sending.map((upload) => <div key={upload.key} className="border-t px-5 py-3"><UploadRow upload={upload} /></div>)}
            {arriving.map((file) => (
                <div key={file.id} className="border-t px-5 py-3 text-sm">
                    <p className="break-words">{file.filename}</p>
                    {file.status === 'quarantined' && <p className="mt-0.5 text-muted-foreground">Security check{file.slow && ', which takes longer than usual'}. It is filed when that is done.</p>}
                    {file.status === 'held' && <p className="mt-0.5 text-warn">Held. {file.reject_reason}</p>}
                    {file.status === 'rejected' && <p className="mt-0.5 text-destructive">Not filed. {file.reject_reason}</p>}
                    {file.status === 'inbox' && <p className="mt-0.5 text-muted-foreground">It could not be filed here any more, so it waits in <Link href={`/inbox?item=${file.id}`} className="text-primary underline underline-offset-4">your Inbox</Link>.</p>}
                    {file.status === 'same_file' && <p className="mt-0.5 text-muted-foreground">This file is already in Recordant. Choose in <Link href={`/inbox?item=${file.id}`} className="text-primary underline underline-offset-4">your Inbox</Link> whether to use the one that is there.</p>}
                </div>
            ))}
            {filed.length > 0 && !checking && <p className="border-t px-5 py-3 text-sm break-words text-ok">{filed.join(', ')} was filed.</p>}
        </div>
    );
}
