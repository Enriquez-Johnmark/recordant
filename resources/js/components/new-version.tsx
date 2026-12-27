// Uploading a new Version of a Document (W2.13, D-158). It is checked like
// any upload and arrives as a Draft; until then only the person who sent it
// sees it here.
import { usePoll } from '@inertiajs/react';
import { type RefObject, useEffect, useRef, useState } from 'react';
import { UploadRow, useUploadsHere } from '@/components/upload-row';
import { type Arriving, arrived } from '@/lib/document-page';
import { startUpload, type Upload } from '@/lib/uploads';

/** What a finished check changes on the page. */
const CHANGED = ['arriving', 'versions', 'activity'];

export function useNewVersion(document: string) {
    const input = useRef<HTMLInputElement>(null);
    const [sent, setSent] = useState<Arriving | null>(null);
    const home = `/documents/${document}`;
    const sending = useUploadsHere(home, CHANGED, ({ id, name }) => id && setSent({ id, filename: name, status: 'quarantined', reject_reason: null, slow: false }));

    function send(files: FileList | null) {
        const file = files?.[0];
        if (!file) return;
        startUpload(file, home, { url: `${home}/versions` });
        // So that the same file can be chosen again.
        if (input.current) input.current.value = '';
    }

    return { input, sending, sent, send, choose: () => input.current?.click(), busy: sending.some((upload) => upload.state !== 'failed') };
}

export function VersionInput({ input, onChoose }: { input: RefObject<HTMLInputElement | null>; onChoose: (files: FileList | null) => void }) {
    return <input ref={input} type="file" hidden aria-label="The new Version’s file" data-testid="version-input" onChange={(e) => onChoose(e.target.files)} />;
}

export function OnTheWay({ sending, sent, arriving }: { sending: Upload[]; sent: Arriving | null; arriving: Arriving[] }) {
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

    return (
        <div aria-live="polite" className="empty:hidden">
            {sending.map((upload) => <div key={upload.key} className="border-t px-5 py-4"><UploadRow upload={upload} /></div>)}
            {arriving.map((upload) => (
                <div key={upload.id} className="border-t px-5 py-4 text-sm">
                    <p className="break-words">{upload.filename}</p>
                    {upload.status === 'quarantined' ? (
                        <p className="mt-1 text-muted-foreground">Security check{upload.slow && ', which takes longer than usual'}. It is added as a Draft when that is done.</p>
                    ) : upload.status === 'held' ? (
                        <p className="mt-1 text-warn">Held. {upload.reject_reason}</p>
                    ) : (
                        <p className="mt-1 text-destructive">Not added. {upload.reject_reason}</p>
                    )}
                </div>
            ))}
            {added.length > 0 && !checking && sending.length === 0 && <p className="border-t px-5 py-4 text-sm break-words text-ok">{added.join(', ')} was added as a Draft.</p>}
        </div>
    );
}
