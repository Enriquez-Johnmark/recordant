// "This file is already in Recordant" (W3.8, D-194): the Documents that hold
// the same file as an Inbox item, as far as the person may know of them. They
// use one that is there, or go on and file theirs. Where they may know of
// none, nothing is shown, whether there is one or not (D-056).
import { Link, router } from '@inertiajs/react';
import { Copy } from 'lucide-react';
import { useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { placeLine, type SameFile } from '@/lib/same-file';
import type { InboxItem } from '@/types';

const SHOWN = 5;

export function SameFileNotice({ item }: { item: InboxItem }) {
    const [busy, setBusy] = useState(false);
    const [all, setAll] = useState(false);
    const [refused, setRefused] = useState<string>();
    if (item.same.length === 0) return null;
    const shown = all ? item.same : item.same.slice(0, SHOWN);

    function choose(same: SameFile) {
        router.post(`/inbox/${item.document_id}/use-existing`, { document: same.id }, {
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            // Such as when that Document has no room for the Link.
            onError: (errors) => setRefused(Object.values(errors)[0]),
        });
    }

    return (
        <section aria-labelledby="same-file" className="border-b bg-muted/60 p-5">
            <h3 id="same-file" className="flex items-center gap-2 text-sm font-semibold"><Copy className="size-4 shrink-0 text-muted-foreground" aria-hidden /> This file is already in Recordant</h3>
            <p className="mt-1 text-xs text-foreground/80">Use the one that is there and this item leaves the Inbox, or file it below all the same.</p>
            <ul aria-label="The same file" className="mt-3 space-y-3">
                {shown.map((same) => {
                    // A link asked for on a Contact's or Project's page goes with it.
                    const linked = same.place === 'filed' && item.sent_to !== null;
                    const usable = same.place !== 'trash' && (!linked || same.can_link);
                    return (
                        <li key={same.id} className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
                            <div className="min-w-0 flex-1 basis-48">
                                <p className="text-sm font-medium break-words">
                                    {same.place === 'filed' ? <Link href={`/documents/${same.id}`} className="text-primary underline underline-offset-4">{same.title}</Link> : same.title}
                                </p>
                                <p className="mt-0.5 text-xs break-words text-foreground/80">{placeLine(same)}</p>
                                {linked && <p className="mt-0.5 text-xs break-words text-foreground/80">{same.can_link ? `It is then linked to ${item.sent_to}.` : `You can only view it, so you can’t link it to ${item.sent_to}.`}</p>}
                            </div>
                            {usable && <Button type="button" size="sm" variant="outline" disabled={busy} aria-label={`Use the one that is there: ${same.title}`} onClick={() => choose(same)}>Use the one that is there</Button>}
                            {same.place === 'trash' && <Link href="/trash" className="text-sm text-primary underline underline-offset-4">Open Trash</Link>}
                        </li>
                    );
                })}
            </ul>
            {refused && <div className="mt-3"><FieldError message={refused} /></div>}
            {!all && item.same.length > SHOWN && <Button type="button" size="sm" variant="ghost" className="mt-2" onClick={() => setAll(true)}>Show {item.same.length - SHOWN} more</Button>}
            {all && item.same_more > 0 && <p className="mt-3 text-xs text-foreground/80">And in {item.same_more} more that you can open.</p>}
        </section>
    );
}
