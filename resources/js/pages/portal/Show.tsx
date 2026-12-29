// One company's portal (W12.2, D-250): what it asks of the person, what they
// sent, and the Folders open to them.
import { Head, Link } from '@inertiajs/react';
import { ChevronRight, Folder, Upload } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { UploadRow, useUploadsHere } from '@/components/upload-row';
import PortalLayout from '@/layouts/PortalLayout';
import { useAsking } from '@/lib/asking';
import { formatTime } from '@/lib/format';
import { askedBy, askedFor, type Host, SENT, type SentFile, type Shelf, type ToAnswer } from '@/lib/portal';
import { startUpload } from '@/lib/uploads';

const CHANGED = ['requests', 'sent'];

type Props = { host: Host; requests: ToAnswer[]; sent: SentFile[]; folders: Shelf[] };

export default function Show({ host, requests, sent, folders }: Props) {
    const home = `/portal/${host.id}`;
    const uploads = useUploadsHere(home, CHANGED);
    const checking = sent.some(({ state }) => state === 'checking');
    const { start, stop } = useAsking(5000, CHANGED);
    useEffect(() => {
        if (!checking) return undefined;
        start();
        return stop;
    }, [checking, start, stop]);
    const nothing = requests.length === 0 && folders.length === 0;

    return (
        <PortalLayout host={host}>
            <Head title={`Client portal of ${host.name}`} />
            <h1 className="text-2xl font-semibold tracking-tight break-words">{host.name}</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                {nothing ? `${host.name} has opened nothing to you yet, and asks you for nothing. You get an email when that changes.` : `The documents ${host.name} opened to you, and what it asks you for.`}
            </p>

            {requests.length > 0 && (
                <section aria-labelledby="asked-title" className="mt-8">
                    <h2 id="asked-title" className="text-base font-semibold">Asked of you</h2>
                    <ul className="mt-3 divide-y rounded-lg border bg-card">
                        {requests.map((request) => <Asked key={request.id} home={home} request={request} />)}
                    </ul>
                </section>
            )}
            <div aria-live="polite" className="empty:hidden">
                {uploads.length > 0 && <ul aria-label="On their way" className="mt-3 divide-y rounded-lg border bg-card">{uploads.map((upload) => <li key={upload.key} className="p-4"><UploadRow upload={upload} /></li>)}</ul>}
            </div>

            {sent.length > 0 && (
                <section aria-labelledby="sent-title" className="mt-8">
                    <h2 id="sent-title" className="text-base font-semibold">What you sent</h2>
                    <ul className="mt-3 divide-y rounded-lg border bg-card">
                        {sent.map((file) => {
                            const { label, tone } = SENT[file.state];
                            return (
                                <li key={file.id} className="flex flex-wrap items-start justify-between gap-x-4 gap-y-1.5 px-5 py-3 text-sm">
                                    <div className="min-w-0 basis-60 grow">
                                        <p className="font-medium break-words">{file.filename}</p>
                                        <p className="mt-0.5 text-xs text-muted-foreground">{formatTime(file.sent_at)}</p>
                                        {file.reason && <p className="mt-1 max-w-prose break-words">{file.reason}</p>}
                                    </div>
                                    <StatusLabel tone={tone}>{label}</StatusLabel>
                                </li>
                            );
                        })}
                    </ul>
                </section>
            )}

            {folders.length > 0 && (
                <section aria-labelledby="folders-title" className="mt-8">
                    <h2 id="folders-title" className="text-base font-semibold">Folders</h2>
                    <ul className="mt-3 divide-y rounded-lg border bg-card">
                        {folders.map(({ id, path }) => (
                            <li key={id}>
                                <Link href={`${home}/folders/${id}`} className="flex min-h-12 items-center gap-3 px-5 py-3 text-sm font-medium outline-none hover:bg-muted/50 focus-visible:ring-[3px] focus-visible:ring-ring/50">
                                    <Folder className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                                    <span className="min-w-0 grow break-words">{path}</span>
                                    <ChevronRight className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                                </Link>
                            </li>
                        ))}
                    </ul>
                </section>
            )}
        </PortalLayout>
    );
}

function Asked({ home, request }: { home: string; request: ToAnswer }) {
    const input = useRef<HTMLInputElement>(null);
    const what = askedFor(request);

    function send(files: FileList | null) {
        const to = { url: `${home}/requests/${request.id}/files`, base: `${home}/uploads` };
        for (const file of files ?? []) startUpload(file, home, to);
        // So that the same file can be chosen again.
        if (input.current) input.current.value = '';
    }

    return (
        <li className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3 px-5 py-4 text-sm">
            <div className="min-w-0 basis-60 grow">
                <p className="font-medium break-words">{what}</p>
                <p className="mt-0.5 break-words text-muted-foreground">{askedBy(request)}</p>
            </div>
            <div className="flex flex-wrap items-center gap-3">
                {request.overdue && <StatusLabel tone="warn">Overdue</StatusLabel>}
                {/* We name no kind of file, or a phone would turn its photos into another one (D-191). */}
                <input ref={input} type="file" multiple hidden onChange={(e) => send(e.target.files)} data-testid={`send-${request.id}`} />
                <Button onClick={() => input.current?.click()}><Upload aria-hidden /> Send a file<span className="sr-only"> for {what}</span></Button>
            </div>
        </li>
    );
}
