// The Activity panel of a Document's page (W2.13, D-158): what happened to
// it and its Versions, newest first, in plain sentences with the old and new
// values. The server sends changes to someone who contributes, views and
// downloads too to someone who manages the Folder, and nothing with View.
// A Contact's page has the same panel (W6.1), for those who may change it.
import { Link, router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import { EntryTime, EntryWords } from '@/components/entry-words';
import { Button } from '@/components/ui/button';
import type { ActivityPanel, DocumentEntry } from '@/lib/document-page';
import type { SharedProps } from '@/types';

export function DocumentActivity({ page, about, empty, panel }: {
    /** The address of the page the panel is on. */
    page: string;
    /** The Document or Contact it is about. */
    about: string;
    /** What it says when there is nothing. */
    empty: string;
    panel: ActivityPanel;
}) {
    const [busy, setBusy] = useState(false);
    const { entries, more } = panel;
    const { auth } = usePage<SharedProps>().props;

    function showMore() {
        const shown = entries.length;
        router.get(page, { entries: more }, {
            only: ['activity'],
            preserveState: true,
            preserveScroll: true,
            replace: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            // The button may be gone, so focus goes to the first entry added.
            onSuccess: () => document.querySelector<HTMLElement>(`#activity-entries > li:nth-child(${shown + 1})`)?.focus(),
        });
    }

    return (
        <section aria-labelledby="activity-title" className="min-w-0 rounded-lg border bg-card">
            <div className="p-5 pb-4">
                <h2 id="activity-title" className="text-base font-semibold">Activity</h2>
                {entries.length === 0 && <p className="mt-1 text-sm text-muted-foreground">{empty}</p>}
            </div>
            {entries.length > 0 && (
                <ol id="activity-entries" className="divide-y border-t">
                    {entries.map((entry) => <EntryItem key={entry.id} entry={entry} />)}
                </ol>
            )}
            {(more !== null || (auth.can.admin && entries.length > 0)) && (
                <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-t px-5 py-3">
                    {more !== null && <Button variant="outline" size="sm" disabled={busy} onClick={showMore}>{busy ? 'Loading…' : 'Show more'}</Button>}
                    {/* Where it can be filtered and exported (W5.4). */}
                    {auth.can.admin && (
                        <Link href={`/activity?about=${about}`} className="rounded-sm text-sm font-medium text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">See it on the Activity page</Link>
                    )}
                </div>
            )}
        </section>
    );
}

function EntryItem({ entry }: { entry: DocumentEntry }) {
    return (
        <li tabIndex={-1} className="px-5 py-3 text-sm outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:ring-inset">
            <EntryWords told={entry} />
            <p className="mt-1 text-xs text-muted-foreground tabular-nums"><EntryTime at={entry.at} /></p>
        </li>
    );
}
