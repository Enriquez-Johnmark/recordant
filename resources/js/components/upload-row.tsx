// One file on its way (W3.2, D-191), on its own page and in the panel.
import { router, usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useSyncExternalStore } from 'react';
import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { currentUploads, onUploads, percentOf, retryUpload, stopUpload, type Upload, uploadsAt, uploadsElsewhere } from '@/lib/uploads';
import type { SharedProps } from '@/types';

/** This page's uploads, and those of every other page. */
export function useUploads(home?: string): { here: Upload[]; elsewhere: Upload[] } {
    const page = usePage<SharedProps>();
    const all = useSyncExternalStore(onUploads, currentUploads);
    const company = page.props.auth.company?.id ?? null;
    const path = home ?? page.url.replace(/[?#].*$/, '');
    return { here: uploadsAt(all, path, company), elsewhere: uploadsElsewhere(all, path, company) };
}

/**
 * This page's uploads. One that has arrived makes way for what the server
 * says of it: `only` is read again, and then `onSent` gets it.
 */
export function useUploadsHere(home: string, only: string[], onSent?: (upload: Upload) => void): Upload[] {
    const { here } = useUploads(home);
    const seen = useRef(new Set<string>());
    const told = useRef(onSent);
    useEffect(() => {
        told.current = onSent;
    });
    useEffect(() => {
        for (const upload of here) {
            if (upload.state !== 'sent' || !upload.id || seen.current.has(upload.id)) continue;
            seen.current.add(upload.id);
            // After the page is up to date: a small file may be checked already.
            router.reload({ only, onFinish: () => {
                stopUpload(upload.key);
                told.current?.(upload);
            } });
        }
    }, [here, only]);
    return here;
}

function standing(upload: Upload): string {
    const percent = `${percentOf(upload)}%`;
    if (upload.state === 'queued') return 'Next in line';
    if (upload.state === 'waiting') return `Waiting for the connection · ${percent}`;
    if (upload.state === 'failed') return 'Not sent';
    if (upload.state === 'sent') return 'Sent';
    return upload.progress.resumed ? `Resumed · ${percent}` : percent;
}

export function UploadRow({ upload, children }: { upload: Upload; children?: ReactNode }) {
    const over = upload.state === 'failed' || upload.state === 'sent';
    return (
        <div className="grid gap-1.5 text-sm">
            <p className="flex flex-wrap justify-between gap-x-3">
                <span className="min-w-0 break-words">{upload.name}</span>
                {/* The number is the bar's to say, once and not at every step. */}
                <span className="shrink-0 text-muted-foreground tabular-nums" aria-hidden={upload.state === 'sending'}>{standing(upload)}</span>
            </p>
            {!over && <Progress value={percentOf(upload)} aria-label={`Uploading ${upload.name}`} />}
            {upload.error && <p className="text-destructive">{upload.error}</p>}
            {(upload.state !== 'sent' || children) && (
                <p className="flex flex-wrap items-center gap-2">
                    {upload.state === 'failed' && upload.again && <Button size="sm" variant="outline" aria-label={`Try again: ${upload.name}`} onClick={() => retryUpload(upload.key)}>Try again</Button>}
                    {upload.state !== 'sent' && <Button size="sm" variant="outline" aria-label={`${over ? 'Put away' : 'Stop'}: ${upload.name}`} onClick={() => stopUpload(upload.key)}>{over ? 'Put away' : 'Stop'}</Button>}
                    {children}
                </p>
            )}
        </div>
    );
}
