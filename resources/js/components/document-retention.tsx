// How long a Document is kept, on its page (W11.1, D-236): for whoever can
// open it. An admin who manages its Folder can keep it longer.
import { router } from '@inertiajs/react';
import { useState } from 'react';
import { InPlace } from '@/components/in-place';
import { KeepLongerForm } from '@/components/keep-longer';
import { useProjectWord } from '@/components/project-parts';
import { Button } from '@/components/ui/button';
import { formatDay } from '@/lib/format';
import { type DocumentRetention as Retention, ruleLine, untilLine } from '@/lib/retention';

export function DocumentRetention({ document, retention, canChange, open, onToggle, onClose }: { document: string; retention: Retention; canChange: boolean; open: boolean; onToggle: () => void; onClose: () => void }) {
    const { one } = useProjectWord();
    const { rule, longer } = retention;
    const [busy, setBusy] = useState(false);
    const [failed, setFailed] = useState(false);

    const undo = () => router.delete(`/documents/${document}/keep-longer`, {
        preserveScroll: true,
        onStart: () => { setBusy(true); setFailed(false); },
        onFinish: () => setBusy(false),
        onError: () => setFailed(true),
    });

    return (
        <>
            <p className="mt-1 text-sm">{untilLine(retention, one)}</p>
            <dl className="mt-3 grid gap-3 text-sm empty:hidden">
                {rule && (
                    <div>
                        <dt className="text-muted-foreground">By its type</dt>
                        <dd className="break-words">{ruleLine(rule, one)}</dd>
                        <dd className="break-words text-muted-foreground">{rule.source}</dd>
                    </div>
                )}
                {longer && (
                    <div>
                        <dt className="text-muted-foreground">Kept longer by {longer.by ?? 'someone who has left'}</dt>
                        <dd>Until {formatDay(longer.until)}</dd>
                        <dd className="break-words whitespace-pre-line text-muted-foreground">{longer.reason}</dd>
                    </div>
                )}
            </dl>
            {failed && <p role="alert" className="mt-3 text-sm text-destructive">Nothing was changed. Try again.</p>}
            {canChange && (
                <div className="mt-4 flex flex-wrap gap-2">
                    <Button variant="outline" size="sm" aria-expanded={open} onClick={onToggle}>{longer ? 'Change the day' : 'Keep longer'}</Button>
                    {longer && <Button variant="ghost" size="sm" disabled={busy} onClick={undo}>{busy ? 'Saving…' : 'Keep as usual'}</Button>}
                </div>
            )}
            {canChange && open && (
                <InPlace as="h3" title="Keep it longer" hint={rule ? 'Until a day after the one its type says.' : 'Its type has no rule of its own.'} onClose={onClose}>
                    <KeepLongerForm document={document} now={longer} onClose={onClose} />
                </InPlace>
            )}
        </>
    );
}
