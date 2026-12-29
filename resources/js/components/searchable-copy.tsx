// The searchable copy of a scan on the Document page (W9.5, D-213): made when
// someone who may download asks for it, then downloaded as often as they like.
// It stands in the row of the file's own button, with what it says under them.
import { router } from '@inertiajs/react';
import { Download, FileSearch } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Button } from '@/components/ui/button';
import { useAsking } from '@/lib/asking';
import type { Copy } from '@/lib/document-page';

export function SearchableCopy({ document, number, copy }: { document: string; number: number; copy: Copy }) {
    const address = `/documents/${document}/versions/${number}/searchable-copy`;
    const [busy, setBusy] = useState(false);
    const [refusal, setRefusal] = useState<string | null>(null);
    const { start, stop } = useAsking(3000, ['versions']);
    useEffect(() => {
        if (copy === 'making') start();
        return stop;
    }, [copy, start, stop]);

    function make() {
        setRefusal(null);
        router.post(address, {}, {
            preserveScroll: true,
            preserveState: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onError: (errors) => setRefusal(errors.copy ?? null),
        });
    }

    return (
        <>
            {copy === 'ready' ? (
                <Button asChild variant="outline" size="sm">
                    <a href={`${address}/download`} aria-label={`Download searchable copy, v${number}`}><Download aria-hidden /> Download searchable copy</a>
                </Button>
            ) : copy !== 'making' && (
                <Button variant="outline" size="sm" disabled={busy} onClick={make} aria-label={`${copy === 'failed' ? 'Try again to make' : 'Make'} searchable copy, v${number}`}>
                    <FileSearch aria-hidden /> {copy === 'failed' ? 'Try again' : 'Make searchable copy'}
                </Button>
            )}
            <output className="block w-full max-w-prose text-xs text-muted-foreground empty:hidden">
                {copy === 'making' && <span>Making a searchable copy. A long scan takes a few minutes, and you can leave this page.</span>}
                {copy === 'ready' && <span>The same pages as PDF/A, with words you can select and search. The original stays the record.</span>}
                {copy === 'failed' && <span className="text-destructive">The searchable copy couldn’t be made. Write to us if it happens again.</span>}
            </output>
            {refusal && <p role="alert" className="w-full text-sm text-destructive">{refusal}</p>}
        </>
    );
}
