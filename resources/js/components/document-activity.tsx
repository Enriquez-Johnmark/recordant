// The Activity panel of a Document's page (W2.13, D-158): what happened to
// it and its Versions, newest first, in plain sentences with the old and new
// values. The server sends changes to someone who contributes, views and
// downloads too to someone who manages the Folder, and nothing with View.
import { router } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { type ActivityPanel, type Changed, describe, type DocumentEntry } from '@/lib/document-page';
import { formatDate, formatTime } from '@/lib/format';

export function DocumentActivity({ document, panel }: { document: string; panel: ActivityPanel }) {
    const [busy, setBusy] = useState(false);
    const { entries, more } = panel;

    function showMore() {
        const shown = entries.length;
        router.get(`/documents/${document}`, { entries: more }, {
            only: ['activity'],
            preserveState: true,
            preserveScroll: true,
            replace: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            // The button may be gone, so focus goes to the first entry added.
            onSuccess: () => globalThis.document.querySelector<HTMLElement>(`#activity-entries > li:nth-child(${shown + 1})`)?.focus(),
        });
    }

    return (
        <section aria-labelledby="activity-title" className="min-w-0 rounded-lg border bg-card">
            <div className="p-5 pb-4">
                <h2 id="activity-title" className="text-base font-semibold">Activity</h2>
                {entries.length === 0 && <p className="mt-1 text-sm text-muted-foreground">Nothing has happened to this Document yet.</p>}
            </div>
            {entries.length > 0 && (
                <ol id="activity-entries" className="divide-y border-t">
                    {entries.map((entry) => <EntryItem key={entry.id} entry={entry} />)}
                </ol>
            )}
            {more !== null && (
                <div className="border-t px-5 py-3">
                    <Button variant="outline" size="sm" disabled={busy} onClick={showMore}>{busy ? 'Loading…' : 'Show more'}</Button>
                </div>
            )}
        </section>
    );
}

function EntryItem({ entry }: { entry: DocumentEntry }) {
    const { who, did, notes, changes } = describe(entry);
    return (
        <li tabIndex={-1} className="px-5 py-3 text-sm outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:ring-inset">
            <p className="break-words">{who !== null && <span className="font-medium">{who} </span>}{did}</p>
            {changes.length > 0 && (
                <ul className="mt-1 grid gap-0.5">
                    {changes.map((change, index) => <Change key={`${index} ${change.label}`} change={change} />)}
                </ul>
            )}
            {notes.map((note) => <p key={note} className="mt-1 break-words whitespace-pre-line">{note}</p>)}
            <p className="mt-1 text-xs text-muted-foreground tabular-nums">
                <time dateTime={entry.at} title={formatDate(entry.at)}>{formatDate(entry.at)}, {formatTime(entry.at).split(', ').at(-1)}</time>
            </p>
        </li>
    );
}

function Change({ change: { label, from, to } }: { change: Changed }) {
    if (from === null) return <li className="break-words">{label}: added {to}</li>;
    if (to === null) return <li className="break-words">{label}: removed {from}</li>;
    return <li className="break-words">{label}: {from} <span aria-hidden>→</span><span className="sr-only"> changed to </span> {to}</li>;
}
