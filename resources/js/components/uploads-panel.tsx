// The uploads of the other pages, in a corner of every page (W3.2, D-191):
// a line that says how they are, which opens to show each.
import { Link } from '@inertiajs/react';
import { ChevronDown, ChevronUp } from 'lucide-react';
import { useEffect, useState } from 'react';
import { ImportPanel } from '@/components/import-sending';
import { UploadRow, useUploads } from '@/components/upload-row';
import { stopUpload, summary } from '@/lib/uploads';

/** The uploads and, above them, the import this tab is sending (W15.4). */
export function UploadsPanel() {
    return (
        <div className="fixed inset-x-3 bottom-3 z-20 grid gap-2 sm:left-auto sm:w-80">
            <ImportPanel />
            <UploadsOfOthers />
        </div>
    );
}

function UploadsOfOthers() {
    const { elsewhere } = useUploads();
    const [open, setOpen] = useState(false);
    const failed = elsewhere.some(({ state }) => state === 'failed');
    const sent = elsewhere.filter(({ state }) => state === 'sent');
    const finished = elsewhere.length > 0 && sent.length === elsewhere.length;

    // It goes by itself once everything has arrived, unless it is being read.
    useEffect(() => {
        if (!finished || open) return undefined;
        const timer = setTimeout(() => {
            for (const { key } of sent) stopUpload(key);
        }, 8000);
        return () => clearTimeout(timer);
    }, [finished, open, sent]);

    if (elsewhere.length === 0) return null;
    const Icon = open ? ChevronDown : ChevronUp;
    return (
        <section aria-label="Uploads" className="rounded-lg border bg-card text-sm shadow-lg">
            {open && (
                <ul className="max-h-[50dvh] divide-y overflow-y-auto border-b">
                    {elsewhere.map((upload) => (
                        <li key={upload.key} className="p-4">
                            <UploadRow upload={upload}>
                                <Link href={upload.home} className="rounded-sm px-1 py-1.5 text-primary underline underline-offset-4">{upload.home === '/inbox' ? 'Open the Inbox' : 'Open its page'}</Link>
                            </UploadRow>
                        </li>
                    ))}
                </ul>
            )}
            <button type="button" aria-expanded={open} onClick={() => setOpen(!open)}
                className="flex min-h-11 w-full items-center justify-between gap-3 rounded-lg px-4 py-2 text-left font-medium outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50">
                <span className={failed ? 'text-destructive' : 'tabular-nums'}>{summary(elsewhere)}</span>
                <Icon className="size-4 shrink-0 text-muted-foreground" aria-hidden />
            </button>
        </section>
    );
}
