// The foot of the filing panel (W3.7, D-247): file it, or take it out of the
// Inbox because nobody needs it, which asks once, in place.
import { router } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import type { InboxItem } from '@/types';

export function TakeOut({ item, children }: { item: InboxItem; children: ReactNode }) {
    const [asking, setAsking] = useState(false);
    const [busy, setBusy] = useState(false);
    const first = useRef<HTMLButtonElement>(null);
    const opener = useRef<HTMLButtonElement>(null);
    const [asked, setAsked] = useState(false);

    // The keyboard goes with the question, and back to the button after it.
    useEffect(() => {
        if (asking) first.current?.focus();
        else if (asked) opener.current?.focus();
    }, [asking, asked]);

    if (!asking) {
        return (
            <div className="flex flex-wrap items-center justify-between gap-2 border-t p-4">
                <Button ref={opener} type="button" variant="outline" onClick={() => { setAsking(true); setAsked(true); }}>Not needed</Button>
                {children}
            </div>
        );
    }
    return (
        <fieldset aria-labelledby="take-out" className="space-y-3 border-t bg-muted/60 p-4">
            <p id="take-out" className="text-sm">
                <span className="font-medium">Take this file out of the Inbox?</span> You can put it back for 30 days. Then it is deleted for good.
            </p>
            <div className="flex flex-wrap gap-2">
                <Button ref={first} type="button" size="sm" disabled={busy} onClick={() => router.post(`/inbox/${item.document_id}/take-out`, {}, {
                    onStart: () => setBusy(true),
                    onFinish: () => setBusy(false),
                })}>Take it out</Button>
                <Button type="button" size="sm" variant="outline" disabled={busy} onClick={() => setAsking(false)}>Keep it</Button>
            </div>
        </fieldset>
    );
}

