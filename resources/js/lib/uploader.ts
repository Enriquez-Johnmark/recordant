// Resumable upload straight to quarantine storage (D-122 criterion 1).
// Bytes go from the browser to storage through short-lived signed URLs; this
// app only starts, signs, checks and completes. If the page is closed or the
// network drops, picking the same file again resumes from the parts storage
// already holds.

import { companyHeaders } from './company.ts';

export type UploadProgress = { loaded: number; total: number; resumed: boolean };

type UploadState = { id: string; status: string; part_size: number; part_count: number; uploaded?: number[] };

const CONCURRENCY = 3;
const SIGN_BATCH = 10;

function xsrfToken(): string {
    const match = document.cookie.match(/(?:^|; )XSRF-TOKEN=([^;]*)/);
    return match?.[1] ? decodeURIComponent(match[1]) : '';
}

async function api<T>(method: string, url: string, body?: unknown): Promise<T> {
    const response = await fetch(url, {
        method,
        credentials: 'same-origin',
        headers: {
            Accept: 'application/json',
            'Content-Type': 'application/json',
            'X-XSRF-TOKEN': xsrfToken(),
            ...companyHeaders(),
        },
        body: body === undefined ? null : JSON.stringify(body),
    });
    if (!response.ok) {
        const detail = await response.json().catch(() => null);
        const message = detail?.errors ? Object.values(detail.errors).flat().join(' ') : detail?.message;
        throw new Error(message || `The server answered ${response.status}.`);
    }
    return response.json() as Promise<T>;
}

/** Where a file goes: the address that starts the upload, and what it is told besides the file. */
export type Destination = { url: string; more?: Record<string, string> };

/** The same file sent to the Inbox and to a Document are two uploads, and so are two choices for a Contact. */
function fingerprint(file: File, to: Destination | null) {
    return ['recordant-upload', file.name, file.size, file.lastModified, ...(to ? [to.url, ...Object.values(to.more ?? {})] : [])].join(':');
}

function putPart(url: string, blob: Blob, onProgress: (sent: number) => void, signal: AbortSignal): Promise<void> {
    return new Promise((resolve, reject) => {
        const xhr = new XMLHttpRequest();
        xhr.open('PUT', url);
        xhr.upload.addEventListener('progress', (event) => onProgress(event.loaded));
        xhr.addEventListener('load', () => (xhr.status >= 200 && xhr.status < 300 ? resolve() : reject(new Error(`Storage refused a part (${xhr.status}).`))));
        xhr.addEventListener('error', () => reject(new Error('The connection to storage dropped.')));
        xhr.addEventListener('abort', () => reject(new DOMException('Upload paused', 'AbortError')));
        signal.addEventListener('abort', () => xhr.abort(), { once: true });
        xhr.send(blob);
    });
}

/** Send `file` to the Inbox, or where `to` says: a Document (W2.13), a Contact or a Project (W6.4). */
export async function uploadFile(file: File, onProgress: (progress: UploadProgress) => void, signal: AbortSignal, to: Destination | null = null): Promise<string> {
    const key = fingerprint(file, to);
    let state: UploadState | null = null;
    let resumed = false;

    const saved = localStorage.getItem(key);
    if (saved) {
        try {
            state = await api<UploadState>('GET', `/uploads/${saved}`);
            resumed = state.status === 'uploading';
            if (!resumed) {
                localStorage.removeItem(key);
                return state.id;
            }
        } catch {
            localStorage.removeItem(key);
            state = null;
        }
    }

    if (!state) {
        state = await api<UploadState>('POST', to?.url ?? '/uploads', {
            ...to?.more,
            filename: file.name,
            mime_type: file.type || 'application/octet-stream',
            size: file.size,
        });
        state.uploaded = [];
        localStorage.setItem(key, state.id);
    }

    const { id, part_size: partSize, part_count: partCount } = state;
    const partBytes = (n: number) => Math.min(partSize, file.size - (n - 1) * partSize);
    const done = new Set(state.uploaded ?? []);
    const inFlight = new Map<number, number>();
    let finished = [...done].reduce((sum, n) => sum + partBytes(n), 0);
    const report = () => {
        const sending = [...inFlight.values()].reduce((a, b) => a + b, 0);
        onProgress({ loaded: finished + sending, total: file.size, resumed });
    };
    report();

    // After a failure no new part starts, but parts already in flight finish:
    // storage keeps them, so a resume only sends what's truly missing.
    let failure: unknown = null;
    const todo = Array.from({ length: partCount }, (_, i) => i + 1).filter((n) => !done.has(n));
    // oxlint-disable-next-line no-unmodified-loop-condition -- `failure` is set by the workers awaited inside the loop.
    for (let i = 0; i < todo.length && !failure; i += SIGN_BATCH) {
        const batch = todo.slice(i, i + SIGN_BATCH);
        const { parts } = await api<{ parts: { part: number; url: string }[] }>('POST', `/uploads/${id}/parts`, { parts: batch });
        const queue = [...parts];
        const worker = async () => {
            for (let next = queue.shift(); next && !failure; next = queue.shift()) {
                const { part, url } = next;
                const start = (part - 1) * partSize;
                try {
                    await putPart(url, file.slice(start, start + partBytes(part)), (sent) => {
                        inFlight.set(part, sent);
                        report();
                    }, signal);
                    finished += partBytes(part);
                } catch (error) {
                    failure ??= error;
                } finally {
                    inFlight.delete(part);
                    report();
                }
            }
        };
        await Promise.all(Array.from({ length: Math.min(CONCURRENCY, queue.length) }, worker));
    }
    if (failure) throw failure;

    await api('POST', `/uploads/${id}/complete`, {});
    localStorage.removeItem(key);
    return id;
}
