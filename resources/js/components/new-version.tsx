// Uploading a new Version of a Document (W2.13, D-158). It is checked like
// any upload and arrives as a Draft; until then only the person who sent it
// sees it here.
import { router, usePoll } from '@inertiajs/react';
import { type RefObject, useEffect, useRef, useState } from 'react';
import { Progress } from '@/components/ui/progress';
import { type Arriving, arrived } from '@/lib/document-page';
import { uploadFile, type UploadProgress } from '@/lib/uploader';

/** What a finished check changes on the page. */
const CHANGED = ['arriving', 'versions', 'activity'];

export type Sending = { name: string; progress: UploadProgress | null; error: string | null };

export function useNewVersion(document: string) {
    const input = useRef<HTMLInputElement>(null);
    const [sending, setSending] = useState<Sending | null>(null);
    const [sent, setSent] = useState<Arriving | null>(null);

    async function send(files: FileList | null) {
        const file = files?.[0];
        if (!file) return;
        setSending({ name: file.name, progress: null, error: null });
        try {
            // A part still in flight may report after a failure: the failure stays.
            const id = await uploadFile(file, (progress) => setSending((now) => ({ name: file.name, error: now?.error ?? null, progress })), new AbortController().signal, { url: `/documents/${document}/versions` });
            router.reload({ only: CHANGED, onFinish: () => {
                setSending(null);
                // After the page is up to date: a small file may be checked already.
                setSent({ id, filename: file.name, status: 'quarantined', reject_reason: null });
            } });
        } catch (error) {
            const message = error instanceof Error ? error.message : 'The upload failed.';
            setSending((now) => ({ name: file.name, progress: now?.progress ?? null, error: message }));
        }
        // The same file can be chosen again, which carries on where it stopped.
        if (input.current) input.current.value = '';
    }

    return { input, sending, sent, send, choose: () => input.current?.click(), busy: sending !== null && sending.error === null };
}

export function VersionInput({ input, onChoose }: { input: RefObject<HTMLInputElement | null>; onChoose: (files: FileList | null) => void }) {
    return <input ref={input} type="file" hidden aria-label="The new Version’s file" data-testid="version-input" onChange={(e) => onChoose(e.target.files)} />;
}

export function OnTheWay({ sending, sent, arriving }: { sending: Sending | null; sent: Arriving | null; arriving: Arriving[] }) {
    const checking = arriving.some((upload) => upload.status === 'quarantined');
    const { start, stop } = usePoll(2000, { only: CHANGED }, { autoStart: false });
    const before = useRef(arriving);
    const [added, setAdded] = useState<string[]>([]);

    useEffect(() => {
        if (checking) start();
        else stop();
        return stop;
    }, [checking, start, stop]);

    useEffect(() => {
        const names = arrived(before.current, arriving);
        before.current = arriving;
        if (names.length > 0) setAdded(names);
    }, [arriving]);

    useEffect(() => {
        if (sent && arrived([sent], before.current).length > 0) setAdded([sent.filename]);
    }, [sent]);

    const percent = sending?.progress ? Math.round((sending.progress.loaded / Math.max(sending.progress.total, 1)) * 100) : 0;

    return (
        <div aria-live="polite" className="empty:hidden">
            {sending && (
                <div className="border-t px-5 py-4 text-sm">
                    <p className="flex justify-between gap-3">
                        <span className="min-w-0 break-words">{sending.name}</span>
                        {/* Read once, not at every step. */}
                        <span className="shrink-0 text-muted-foreground tabular-nums" aria-hidden>{percent}%</span>
                    </p>
                    <Progress value={percent} aria-label={`Uploading ${sending.name}`} className="mt-2" />
                    {sending.error && <p className="mt-2 text-destructive">{sending.error} Choose the file again to resume.</p>}
                </div>
            )}
            {arriving.map((upload) => (
                <div key={upload.id} className="border-t px-5 py-4 text-sm">
                    <p className="break-words">{upload.filename}</p>
                    {upload.status === 'quarantined' ? (
                        <p className="mt-1 text-muted-foreground">Security check. It is added as a Draft when that is done.</p>
                    ) : (
                        <p className="mt-1 text-destructive">Not added. {upload.reject_reason}</p>
                    )}
                </div>
            ))}
            {added.length > 0 && !checking && !sending && <p className="border-t px-5 py-4 text-sm break-words text-ok">{added.join(', ')} was added as a Draft.</p>}
        </div>
    );
}
