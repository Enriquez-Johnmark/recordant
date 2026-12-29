// What was taken out of the Inbox without being filed (W3.7, D-247), under its
// list: until the day it is deleted, whoever sees it there may put it back.
import { router } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { formatCount, formatDay } from '@/lib/format';
import type { AsideItem } from '@/types';

export function TakenOut({ items }: { items: AsideItem[] }) {
    const [busy, setBusy] = useState(false);
    if (items.length === 0) return null;
    return (
        <details className="border-b text-sm">
            <summary className="cursor-pointer px-5 py-4 font-medium">Taken out ({formatCount(items.length)})</summary>
            <ul aria-label="Taken out of the Inbox" className="space-y-4 px-5 pb-5">
                {items.map((item) => (
                    <li key={item.id} className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
                        <div className="min-w-0 flex-1 basis-40">
                            <p className="font-medium break-words">{item.filename}</p>
                            <p className="mt-0.5 text-xs text-muted-foreground">
                                {item.why === 'same_file' ? 'The same file is in Recordant already' : 'Not needed'} · {item.by} · deleted on {formatDay(item.until)}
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
