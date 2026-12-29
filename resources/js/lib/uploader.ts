// Resumable upload straight to quarantine storage (D-122 criterion 1).
// Bytes go from the browser to storage through short-lived signed URLs; this
// app only starts, signs, checks and completes. If the page is closed or the
// network drops, picking the same file again resumes from the parts storage
// already holds.

import { answered as inTheirLanguage } from './answers.ts';
import { companyHeaders } from './company.ts';

export type UploadProgress = { loaded: number; total: number; resumed: boolean };

type UploadState = { id: string; status: string; part_size: number; part_count: number; uploaded?: number[] };

const CONCURRENCY = 3;
const SIGN_BATCH = 10;
/** A phone that lost its signal may leave a part hanging and say nothing. */
const SILENCE = 60_000;

/**
 * What stopped the upload may pass: the connection, or a server that is
 * busy or starting again. Any other error is an answer, and asking again
 * gives the same one.
 */
export class Dropped extends Error {
    /** Something answered: a server, not a lost signal. */
    readonly answered: boolean;

    constructor(message: string, answered = false) {
        super(message);
        this.name = 'Dropped';
        this.answered = answered;
    }
}

/** The file or its place is refused, and will be again (422). */
export class Refused extends Error {}

/** The server no longer has the upload. */
class Gone extends Error {}

function xsrfToken(): string {
    const match = document.cookie.match(/(?:^|; )XSRF-TOKEN=([^;]*)/);
    return match?.[1] ? decodeURIComponent(match[1]) : '';
}

export type Api = <T>(method: string, url: string, body?: unknown) => Promise<T>;

/**
 * Requests for one upload, all in the company it was started in: after a
 * switch to another one they are refused, and never act there (D-146).
 */
export function asker(company: Record<string, string>, signal: AbortSignal | null): Api {
    return async <T,>(method: string, url: string, body?: unknown): Promise<T> => {
        const response = await fetch(url, {
            method,
            credentials: 'same-origin',
            headers: {
                Accept: 'application/json',
                'Content-Type': 'application/json',
                'X-XSRF-TOKEN': xsrfToken(),
                ...company,
            },
            body: body === undefined ? null : JSON.stringify(body),
            signal,
        }).catch((error: unknown) => {
            throw signal?.aborted ? error : new Dropped('The connection dropped.');
        });
        if (!response.ok) {
            const detail = inTheirLanguage(await response.json().catch(() => null));
            const message = (detail?.errors ? Object.values(detail.errors).flat().join(' ') : detail?.message) || `The server answered ${response.status}.`;
            if (response.status === 404) throw new Gone(message);
            if (response.status === 422) throw new Refused(message);
            throw response.status >= 500 || response.status === 429 ? new Dropped(message, true) : new Error(message);
        }
        return inTheirLanguage(await response.json() as T);
    };
}

/** Where a file goes: the address that starts the upload, what it is told besides the file, and where the upload is then found, when not at /uploads (W12.2). */
export type Destination = { url: string; more?: Record<string, string>; base?: string };

const baseOf = (to: Destination | null) => to?.base ?? '/uploads';

/** The same file sent to the Inbox and to a Document are two uploads, and so are two choices for a Contact. */
function fingerprint(file: File, to: Destination | null) {
    return ['recordant-upload', file.name, file.size, file.lastModified, ...(to ? [to.url, ...Object.values(to.more ?? {})] : [])].join(':');
}

function putPart(url: string, blob: Blob, onProgress: (sent: number) => void, signal: AbortSignal): Promise<void> {
    return new Promise((resolve, reject) => {
        const xhr = new XMLHttpRequest();
        const dropped = () => reject(new Dropped('The connection to storage dropped.'));
        let silence: ReturnType<typeof setTimeout>;
        const heard = () => {
            clearTimeout(silence);
            silence = setTimeout(() => {
                dropped();
                xhr.abort();
            }, SILENCE);
        };
        const stop = () => xhr.abort();
        xhr.open('PUT', url);
        xhr.upload.addEventListener('progress', (event) => {
            heard();
            onProgress(event.loaded);
        });
        // A refusal passes too: the address was signed for 15 minutes, and
        // the next try gets a new one.
        xhr.addEventListener('load', () => (xhr.status >= 200 && xhr.status < 300 ? resolve() : reject(new Dropped(`Storage refused a part (${xhr.status}).`, true))));
        xhr.addEventListener('error', dropped);
        xhr.addEventListener('abort', () => reject(new DOMException('Upload stopped', 'AbortError')));
        for (const over of ['load', 'error', 'abort']) {
            xhr.addEventListener(over, () => {
                clearTimeout(silence);
                signal.removeEventListener('abort', stop);
            });
        }
        signal.addEventListener('abort', stop);
        heard();
        xhr.send(blob);
    });
}

/** Give up on `file`: what storage has of it is dropped, and it starts afresh next time. */
export async function cancelUpload(file: File, to: Destination | null, company: Record<string, string>): Promise<void> {
    const key = fingerprint(file, to);
    const id = localStorage.getItem(key);
    localStorage.removeItem(key);
    // Without an answer it goes by itself, after 7 days (D-188).
    if (id) await asker(company, null)('DELETE', `${baseOf(to)}/${id}`).catch(() => {});
}

/**
 * Send `file` to the Inbox, or where `to` says: a Document (W2.13), a Contact
 * or a Project (W6.4). It stops at the first thing that goes wrong; called
 * again it carries on. `lib/uploads.ts` does that (D-191).
 */
export async function uploadFile(file: File, onProgress: (progress: UploadProgress) => void, signal: AbortSignal, to: Destination | null = null, company: Record<string, string> = companyHeaders()): Promise<string> {
    const api = asker(company, signal);
    const key = fingerprint(file, to);
    let state: UploadState | null = null;
    let resumed = false;

    const saved = localStorage.getItem(key);
    if (saved) {
        try {
            state = await api<UploadState>('GET', `${baseOf(to)}/${saved}`);
            resumed = state.status === 'uploading';
            if (!resumed) {
                localStorage.removeItem(key);
                return state.id;
            }
        } catch (error) {
            // Only when it is gone: without a signal nobody can say.
            if (!(error instanceof Gone)) throw error;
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
        const { parts } = await api<{ parts: { part: number; url: string }[] }>('POST', `${baseOf(to)}/${id}/parts`, { parts: batch });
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

    await api('POST', `${baseOf(to)}/${id}/complete`, {});
    localStorage.removeItem(key);
    return id;
}
