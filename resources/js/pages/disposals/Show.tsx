// One disposal (W11.3, D-237). While it waits: what is in it, taking a
// Document out, cancelling it, and approving it with the password, for an
// admin who may. Once it is done: what was deleted, and its certificate.
import { Head, Link, router, useForm } from '@inertiajs/react';
import { ArrowLeft, Download } from 'lucide-react';
import { useState } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { useProjectWord } from '@/components/project-parts';
import { useReentry } from '@/components/reentry-dialog';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import CompanyLayout from '@/layouts/CompanyLayout';
import { allowedLine, approvalLine, decidedLine, type Disposal, documents, type Line, preparedLine, secondLine } from '@/lib/disposals';
import { formatSize } from '@/lib/format';

export default function Show({ shown }: { shown: Disposal }) {
    const waits = shown.state === 'prepared';
    const title = { prepared: 'Disposal that waits', done: 'Certificate of disposal', cancelled: 'Cancelled disposal' }[shown.state];
    return (
        <CompanyLayout>
            <Head title={title} />
            <Link href="/disposals" className="inline-flex items-center gap-1.5 rounded-sm text-sm text-muted-foreground hover:text-foreground"><ArrowLeft aria-hidden className="size-3.5" />Disposals</Link>
            <h1 tabIndex={-1} className="mt-3 text-2xl font-semibold tracking-tight outline-none">{title}</h1>
            <p className="mt-1 text-sm break-words text-muted-foreground">{preparedLine(shown)}</p>
            {!waits && <p className="text-sm break-words text-muted-foreground">{decidedLine(shown)}</p>}
            {shown.state === 'done' && (
                <>
                    <p className="mt-2 max-w-prose text-sm">{secondLine(shown.alone)}</p>
                    <Button variant="outline" size="sm" asChild className="mt-3"><a href={`/disposals/${shown.id}/certificate`} download><Download aria-hidden />Download certificate</a></Button>
                </>
            )}
            <FlashStatus />
            {waits && <Deciding shown={shown} />}

            <section aria-labelledby="in-it" className="mt-6 rounded-lg border bg-card">
                <h2 id="in-it" className="border-b px-5 py-4 text-base font-semibold sm:px-6">{shown.state === 'done' ? `${documents(shown.lines.length)} deleted for good` : documents(shown.lines.length)}</h2>
                {shown.lines.length === 0
                    ? <p className="px-5 py-4 text-sm text-muted-foreground sm:px-6">Nothing is left in it.</p>
                    : <ul aria-labelledby="in-it" className="divide-y">{shown.lines.map((line) => <One key={line.id} disposal={shown} line={line} />)}</ul>}
            </section>
        </CompanyLayout>
    );
}

function One({ disposal, line }: { disposal: Disposal; line: Line }) {
    const { one } = useProjectWord();
    const [busy, setBusy] = useState(false);
    const title = line.title ?? (disposal.state === 'done' ? 'Its title was erased' : 'A Document that is deleted already');
    return (
        <li className="flex flex-wrap items-start justify-between gap-x-6 gap-y-2 px-5 py-3.5 text-sm sm:px-6">
            <div className="min-w-0 basis-72 grow">
                {disposal.state === 'done' || line.title === null
                    ? <p className={line.title === null ? 'text-muted-foreground' : 'font-medium break-words'}>{title}</p>
                    : <Link href={`/documents/${line.id}`} className="rounded-sm font-medium break-words underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{title}</Link>}
                {line.allowed === null
                    ? disposal.state === 'prepared' && <p className="mt-0.5 text-warn">It can’t be disposed of any more, so it is taken out when the rest is approved.</p>
                    : (
                        <>
                            <p className="mt-0.5 break-words text-muted-foreground">{line.allowed.type_name}{line.folder !== null && ` · ${line.folder}`}</p>
                            <p className="mt-1.5 break-words">{allowedLine(line.allowed, one)}</p>
                            <p className="break-words text-muted-foreground">{line.allowed.rule.source}</p>
                        </>
                    )}
                {line.versions.map((version) => (
                    <p key={version.number} className="mt-1.5 text-xs break-all text-muted-foreground">Version {version.number}, {formatSize(version.size)}, SHA-256 {version.sha256}</p>
                ))}
            </div>
            {disposal.state === 'prepared' && (
                <Button variant="outline" size="sm" disabled={busy} aria-label={`Take out: ${title}`}
                    onClick={() => router.delete(`/disposals/${disposal.id}/documents/${line.id}`, { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false) })}>Take out</Button>
            )}
        </li>
    );
}

function Deciding({ shown }: { shown: Disposal }) {
    const form = useForm<{ disposal: string }>({ disposal: '' });
    const reentry = useReentry();
    const [asking, setAsking] = useState(false);
    const going = shown.lines.filter((line) => line.allowed !== null).length;

    function approve() {
        form.post(`/disposals/${shown.id}/approve`, { onSuccess: () => setAsking(false), onError: (refused) => { if (!reentry.askIfNeeded(refused, approve)) setAsking(false); } });
    }

    return (
        <>
            <p className="mt-4 max-w-prose text-sm break-words">{approvalLine(shown)}</p>
            {form.errors.disposal && <Alert variant="destructive" className="mt-4 max-w-prose"><AlertDescription>{form.errors.disposal}</AlertDescription></Alert>}
            <div className="mt-4 flex flex-wrap gap-2">
                {shown.may_approve && <Button variant="destructive" onClick={() => setAsking(true)}>Approve and delete</Button>}
                <Button variant="outline" disabled={form.processing} onClick={() => form.delete(`/disposals/${shown.id}`)}>Cancel disposal</Button>
            </div>
            <Dialog open={asking} onOpenChange={setAsking}>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>Delete {documents(going)} for good?</DialogTitle>
                        <DialogDescription>Every Version and every copy of the files goes. Nobody can bring them back, Recordant included.</DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <Button variant="ghost" onClick={() => setAsking(false)}>Go back</Button>
                        <Button variant="destructive" disabled={form.processing} onClick={approve}>{form.processing ? 'Deleting…' : 'Delete for good'}</Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
            {reentry.dialog}
        </>
    );
}
