// What was taken out of the Inbox without being filed (W3.7, D-247), under its
// list: until the day it is deleted, whoever sees it there may put it back. A
// scan that was split is kept, in a list of its own (W14.4, D-249).
import { router } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { formatCount, formatDay } from '@/lib/format';
import type { AsideItem } from '@/types';

export function TakenOut({ items }: { items: AsideItem[] }) {
    return (
        <>
            <Closed title="Taken out" label="Taken out of the Inbox" items={items.filter((item) => item.why !== 'split')} />
            <Closed title="Split scans" label="Scans that were split" items={items.filter((item) => item.why === 'split')} />
        </>
    );
}

function why(item: AsideItem): string {
    if (item.why === 'split') return `Split by ${item.by} · kept`;
    const reason = item.why === 'same_file' ? 'The same file is in Recordant already' : 'Not needed';
    return `${reason} · ${item.by}${item.until ? ` · deleted on ${formatDay(item.until)}` : ''}`;
}

function Closed({ title, label, items }: { title: string; label: string; items: AsideItem[] }) {
    const [busy, setBusy] = useState(false);
    if (items.length === 0) return null;
    return (
        <details className="border-b text-sm">
            <summary className="cursor-pointer px-5 py-4 font-medium">{title} ({formatCount(items.length)})</summary>
            <ul aria-label={label} className="space-y-4 px-5 pb-5">
                {items.map((item) => (
                    <li key={item.id} className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
                        <div className="min-w-0 flex-1 basis-40">
                            <p className="font-medium break-words">{item.filename}</p>
                            <p className="mt-0.5 text-xs text-muted-foreground">
                                {why(item)}
                            </p>
                        </div>
                        <Button type="button" size="sm" variant="outline" disabled={busy} aria-label={`Put back: ${item.filename}`} onClick={() => router.post(`/inbox/${item.id}/put-back`, {}, {
                            preserveScroll: true,
                            onStart: () => setBusy(true),
                            onFinish: () => setBusy(false),
                        })}>Put back</Button>
                    </li>
                ))}
            </ul>
        </details>
    );
}
