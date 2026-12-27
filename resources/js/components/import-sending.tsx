// The import whose files this tab is sending (W15.4, D-220), on its own page
// and in the corner of every other one.
import { Link, usePage } from '@inertiajs/react';
import { useSyncExternalStore } from 'react';
import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { currentImport, onImport, type Sending, sendingLine, stopSending } from '@/lib/imports';
import type { SharedProps } from '@/types';

/** What this tab is sending, if anything. */
export const useSending = () => useSyncExternalStore(onImport, currentImport);

export function SendingBar({ sending }: { sending: Sending }) {
    return <Progress value={((sending.sent + sending.failed.length) / Math.max(sending.total, 1)) * 100} aria-label="Files sent" />;
}

export function ImportPanel() {
    const page = usePage<SharedProps>();
    const sending = useSending();
    if (!sending) return null;
    const home = `/imports/${sending.id}`;
    const mine = sending.company === (page.props.auth.company?.id ?? null);
    if (mine && page.url.replace(/[?#].*$/, '') === home) return null;
    return (
        <section aria-label="Import" className="grid gap-2 rounded-lg border bg-card p-4 text-sm shadow-lg">
            <p className={sending.state === 'done' && sending.failed.length > 0 ? 'font-medium text-destructive' : 'font-medium tabular-nums'}>Import: {sendingLine(sending)}</p>
            {sending.state !== 'done' && <SendingBar sending={sending} />}
            <div className="flex flex-wrap items-center gap-3">
                {/* Its page is in the company it is for. */}
                {mine && <Link href={home} className="rounded-sm px-1 py-1.5 text-primary underline underline-offset-4">Open its page</Link>}
                {sending.state === 'done' && <Button variant="ghost" size="sm" onClick={stopSending}>Close</Button>}
            </div>
        </section>
    );
}
