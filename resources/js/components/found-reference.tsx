// The number in a QR code or barcode, on a Document without a reference
// number (W14.5, D-218): one click takes it over, as a change of its details.
import { router } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import type { DocumentDetails } from '@/lib/document-page';
import { codeOn, type FoundReference } from '@/lib/findings';

export function UseReference({ document, found }: { document: DocumentDetails; found: FoundReference }) {
    const [busy, setBusy] = useState(false);
    const [refusal, setRefusal] = useState<string | null>(null);

    function use() {
        setRefusal(null);
        router.post(`/documents/${document.document}/details`, {
            revision: document.revision,
            title: document.title,
            document_type: document.type_id,
            reference: found.number,
        }, {
            preserveScroll: true,
            preserveState: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onError: (errors) => setRefusal(Object.values(errors)[0] ?? 'That didn’t work. Try again.'),
        });
    }

    return (
        <div className="mt-4 rounded-md border bg-muted/50 p-3 text-sm">
            <p>No reference is recorded. T{codeOn(found).slice(1)} says <span className="font-mono text-[0.8125rem] break-all">{found.number}</span>.</p>
            <Button variant="outline" size="sm" className="mt-2 bg-card" disabled={busy} onClick={use}>Use as reference</Button>
            {refusal && <p role="alert" className="mt-2 text-destructive">{refusal}</p>}
        </div>
    );
}
