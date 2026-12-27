// Files an admin decides about (W3.3, D-193): each could not be checked
// completely, so nobody can open it until an admin accepts the risk. That asks
// for the password again.
import { router } from '@inertiajs/react';
import { ShieldQuestion } from 'lucide-react';
import { useState } from 'react';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { formatSize, formatTime } from '@/lib/format';
import { heldLine } from '@/lib/unchecked';
import type { HeldFile } from '@/types';

export function HeldFiles({ files }: { files: HeldFile[] }) {
    const reentry = useReentry();
    const [busy, setBusy] = useState<string | null>(null);

    function decide(file: HeldFile, decision: 'accept' | 'refuse') {
        router.post(`/uploads/${file.id}/${decision}`, {}, {
            preserveScroll: true,
            preserveState: true,
            onStart: () => setBusy(file.id),
            onFinish: () => setBusy(null),
            onError: (errors) => reentry.askIfNeeded(errors, () => decide(file, decision)),
        });
    }

    if (files.length === 0) return null;
    return (
        <section aria-labelledby="held-files" className="border-b bg-warn-soft">
            <div className="px-5 pt-4">
                <h2 id="held-files" className="flex items-center gap-2 text-sm font-semibold"><ShieldQuestion className="size-4 shrink-0 text-warn" aria-hidden /> Held files</h2>
                <p className="mt-1 text-xs text-foreground/80">They couldn’t be checked completely. Accept one only if you know who sent it and what it is. After 30 days it is deleted.</p>
            </div>
            <ul aria-label="Held files" className="divide-y divide-warn/20">
                {files.map((file) => (
                    <li key={file.id} className="px-5 py-4">
                        <p className="text-sm font-medium break-words">{file.filename}</p>
                        <p className="mt-0.5 text-xs text-foreground/80">{file.uploader} · {formatTime(file.created_at)} · {formatSize(file.size_bytes)}</p>
                        <p className="mt-1 text-xs">{heldLine(file.held_for)}</p>
                        <div className="mt-3 flex flex-wrap gap-2">
                            <Button size="sm" variant="outline" disabled={busy !== null} aria-label={`Accept the risk, ${file.filename}`} onClick={() => decide(file, 'accept')}>Accept the risk</Button>
                            <Button size="sm" variant="ghost" disabled={busy !== null} aria-label={`Refuse, ${file.filename}`} onClick={() => decide(file, 'refuse')}>Refuse</Button>
                        </div>
                    </li>
                ))}
            </ul>
            {reentry.dialog}
        </section>
    );
}
