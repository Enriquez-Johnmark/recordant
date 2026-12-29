// One import (W15.4, D-220): how far it is, what needs someone, and the
// report of every file.
import { Head, Link, router } from '@inertiajs/react';
import { ArrowLeft, Download } from 'lucide-react';
import { useEffect, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { SendingBar, useSending } from '@/components/import-sending';
import { ImportSource } from '@/components/import-source';
import { Button } from '@/components/ui/button';
import CompanyLayout from '@/layouts/CompanyLayout';
import { useAsking, useQuietly } from '@/lib/asking';
import { folderUrl } from '@/lib/folders';
import { formatCount, formatTime } from '@/lib/format';
import { type Became, becameLine, filesOf, type Import, type Selection, sendImport, sendingLine, stillToSend, stopSending } from '@/lib/imports';

const MOST = 10_000;

export default function Show({ import: one, files, listed }: { import: Import; files: Became[]; listed: number }) {
    const now = useSending();
    const sending = now?.id === one.id ? now : null;
    const active = sending !== null && sending.state !== 'done';
    const moving = active || one.checking > 0;
    const quietly = useQuietly();
    const { start, stop } = useAsking(5000, ['import', 'files']);
    useEffect(() => {
        if (moving) start();
        return stop;
    }, [moving, start, stop]);
    // The last ones, once this tab has sent them.
    useEffect(() => {
        if (sending?.state === 'done') router.reload({ ...quietly(), only: ['import', 'files'] });
    }, [sending?.state, quietly]);

    const waiting = one.held + one.refused + one.inbox + one.not_sent + one.left_out;
    return (
        <CompanyLayout>
            <Head title="Import" />
            <Link href="/imports" className="inline-flex items-center gap-x-1 rounded-sm text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
                <ArrowLeft className="size-3.5 shrink-0" aria-hidden /><span className="sr-only">Back to </span>Imports
            </Link>
            <div className="mt-2 flex flex-wrap items-end justify-between gap-4">
                <div className="min-w-0">
                    <h1 className="text-2xl font-semibold tracking-tight">Import of {filesOf(one.files)}</h1>
                    <p className="mt-1 text-sm text-muted-foreground [overflow-wrap:anywhere]">
                        Started {formatTime(one.started_at)}{one.folder_id && one.folder_name && <>, into <Link href={folderUrl(one.folder_id, 'documents')} className="text-primary underline underline-offset-4">{one.folder_name}</Link></>}
                    </p>
                </div>
                <Button variant="outline" asChild><a href={`/imports/${one.id}/report`} download><Download aria-hidden /> Download the report</a></Button>
            </div>

            {(active || one.to_send > 0 || (sending?.failed.length ?? 0) > 0) && one.open && <Unsent key={one.id} one={one} active={active} />}

            <section aria-labelledby="so-far" className="mt-6 overflow-hidden rounded-lg border bg-card">
                <h2 id="so-far" className="p-5 text-base font-semibold sm:px-6">What became of them</h2>
                <dl className="grid grid-cols-2 gap-px border-t bg-border sm:grid-cols-4">
                    <Count name="Filed" count={one.filed} />
                    <Count name="Being checked" count={one.checking} />
                    <Count name={one.open ? 'Still to be sent' : 'Not sent'} count={one.to_send + one.not_sent} />
                    <Count name="Need a look" count={one.held + one.refused + one.inbox + one.left_out} />
                </dl>
            </section>

            {waiting > 0 && (
                <section aria-labelledby="need" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
                    <h2 id="need" className="text-base font-semibold">Not filed</h2>
                    {one.inbox + one.held > 0 && <p className="mt-1 max-w-prose text-sm text-muted-foreground">Those that wait are in <Link href="/inbox" className="text-primary underline underline-offset-4">the Inbox</Link>, where you decide about each.</p>}
                    <ul className="mt-3 divide-y border-y text-sm">
                        {files.map((file) => (
                            <li key={file.number} className="py-2.5">
                                <p className="font-medium [overflow-wrap:anywhere]">{file.path}</p>
                                <p className="max-w-prose text-muted-foreground">{becameLine(file)}</p>
                            </li>
                        ))}
                        {waiting > listed && <li className="py-2.5 text-muted-foreground">And {formatCount(waiting - listed)} more, in the report.</li>}
                    </ul>
                </section>
            )}
        </CompanyLayout>
    );
}

function Count({ name, count }: { name: string; count: number }) {
    return (
        <div className="flex flex-col-reverse justify-end bg-card px-5 py-4 sm:px-6">
            <dt className="text-sm text-muted-foreground">{name}</dt>
            <dd className="text-xl font-semibold tabular-nums">{formatCount(count)}</dd>
        </div>
    );
}

/** What this tab is sending, or how to carry on with what is not sent. */
function Unsent({ one, active }: { one: Import; active: boolean }) {
    const sending = useSending();
    const failed = sending?.id === one.id ? sending.failed : [];
    const [busy, setBusy] = useState(false);
    const [note, setNote] = useState<string | null>(null);

    async function carryOn({ files }: Selection) {
        setBusy(true);
        setNote(null);
        try {
            const wanted = await stillToSend(one.id);
            const missing = sendImport(one.id, wanted, files);
            if (missing > 0) setNote(`${filesOf(missing)} of this import ${missing === 1 ? 'is' : 'are'} not in what you chose, or changed since.`);
        } catch (error) {
            setNote(error instanceof Error ? error.message : 'Something went wrong. Try again.');
        }
        setBusy(false);
    }

    function end() {
        setBusy(true);
        stopSending();
        router.post(`/imports/${one.id}/stop`, {}, { preserveScroll: true, onFinish: () => setBusy(false) });
    }

    return (
        <section aria-labelledby="sending" className="mt-6 rounded-lg border bg-card p-5 text-sm sm:p-6">
            <h2 id="sending" className="text-base font-semibold">{active ? 'Sending' : `${filesOf(one.to_send)} not sent yet`}</h2>
            {active && sending ? (
                <div className="mt-3 grid gap-2">
                    <p className="tabular-nums">{sendingLine(sending)}</p>
                    <SendingBar sending={sending} />
                    <p className="text-muted-foreground">Keep this tab open until everything is sent. You can go on working in it.</p>
                </div>
            ) : (
                <div className="mt-2 grid gap-4">
                    <p className="max-w-prose text-muted-foreground">Choose the same folder or ZIP files again, and only what is missing is sent.</p>
                    <ImportSource most={MOST} chosen={false} busy={busy} onChoose={(selection) => void carryOn(selection)} />
                </div>
            )}
            {note && <div className="mt-3"><FieldError message={note} /></div>}
            {failed.length > 0 && (
                <ul aria-label="Files that did not go" className="mt-4 max-h-60 divide-y overflow-y-auto border-y">
                    {failed.map(({ path, why }) => <li key={path} className="py-2 [overflow-wrap:anywhere]">{path} <span className="text-muted-foreground">· {why}</span></li>)}
                </ul>
            )}
            <Button className="mt-4" variant="outline" disabled={busy} onClick={end}>End the import without them</Button>
        </section>
    );
}
