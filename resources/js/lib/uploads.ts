// Every upload of this tab (W3.2, D-191): they go on while the person works
// on other pages, wait for a lost connection by themselves, and stop only
// when asked to. `lib/uploader.ts` sends one file once.
import { COMPANY_HEADER, companyHeaders } from './company.ts';
import { cancelUpload, type Destination, Dropped, Refused, uploadFile, type UploadProgress } from './uploader.ts';

export type State =
    /** Its turn comes after others. */
    | 'queued'
    | 'sending'
    /** The connection dropped; it goes on by itself. */
    | 'waiting'
    | 'failed'
    /** All of it has arrived; the checks come next. */
    | 'sent';

export type Upload = {
    readonly key: string;
    readonly name: string;
    /** The address of the page it belongs to, which shows it itself. */
    readonly home: string;
    /** The company it is sent to, whichever one the person works in now. */
    readonly company: string | null;
    readonly state: State;
    readonly progress: UploadProgress;
    readonly error: string | null;
    /** Whether trying again could end differently. */
    readonly again: boolean;
    /** The server's name for it, once it is sent. */
    readonly id: string | null;
};

/** Files on their way at once; each sends three parts at a time. */
const AT_ONCE = 3;
const FIRST_WAIT = 2_000;
const LONGEST_WAIT = 60_000;
/** An answer that never changes is an answer, however busy the server says it is. */
const REFUSALS = 5;

type Job = { file: File; to: Destination | null; company: Record<string, string>; stop: AbortController };

let uploads: readonly Upload[] = [];
const jobs = new Map<string, Job>();
const listeners = new Set<() => void>();
/** Whose uploads these are: someone else may sign in on the same tab. */
let owner: number | null = null;

export const currentUploads = () => uploads;
export const isActive = ({ state }: Upload) => state === 'queued' || state === 'sending' || state === 'waiting';
export const percentOf = ({ progress }: Upload) => Math.floor((progress.loaded / Math.max(progress.total, 1)) * 100);

export function onUploads(listener: () => void): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
}

function show(changed: readonly Upload[]): void {
    uploads = changed;
    for (const listener of listeners) listener();
}

function change(key: string, changes: Partial<Upload>): void {
    show(uploads.map((upload) => (upload.key === key ? { ...upload, ...changes } : upload)));
}

/** Send `file`, now or after the ones before it, for the page at `home`. Its key. */
export function startUpload(file: File, home: string, to: Destination | null = null): string {
    const headers = companyHeaders();
    const company = headers[COMPANY_HEADER] ?? null;
    const key = [company, home, file.name, file.size, file.lastModified, ...Object.values(to?.more ?? {})].join(':');
    const before = uploads.find((upload) => upload.key === key);
    if (before && isActive(before)) return key;
    jobs.set(key, { file, to, company: headers, stop: new AbortController() });
    const upload: Upload = { key, name: file.name, home, company, state: 'queued', progress: { loaded: 0, total: file.size, resumed: false }, error: null, again: false, id: null };
    show([...uploads.filter((other) => other.key !== key), upload]);
    next();
    return key;
}

/** Carry on with one that failed. */
export function retryUpload(key: string): void {
    if (uploads.find((upload) => upload.key === key)?.state !== 'failed') return;
    change(key, { state: 'queued', error: null });
    next();
}

/** Stop one and drop what storage has of it, or put away one that is over. */
export function stopUpload(key: string): void {
    const upload = uploads.find((one) => one.key === key);
    const job = jobs.get(key);
    jobs.delete(key);
    show(uploads.filter((one) => one.key !== key));
    job?.stop.abort();
    if (job && upload && upload.state !== 'sent') void cancelUpload(job.file, job.to, job.company);
    next();
}

/** The person signed in now: another one's uploads stop, and their names go. */
export function uploadsBelongTo(user: number | null): void {
    if (user === owner) return;
    owner = user;
    for (const { stop } of jobs.values()) stop.abort();
    jobs.clear();
    show([]);
}

function next(): void {
    const room = AT_ONCE - uploads.filter(({ state }) => state === 'sending' || state === 'waiting').length;
    for (const { key } of uploads.filter(({ state }) => state === 'queued').slice(0, Math.max(room, 0))) {
        change(key, { state: 'sending' });
        void run(key);
    }
}

async function run(key: string): Promise<void> {
    const job = jobs.get(key);
    if (!job) return;
    // A job may be stopped and the same file chosen again: only the latest speaks.
    const mine = () => jobs.get(key) === job && !job.stop.signal.aborted;
    let wait = FIRST_WAIT;
    let refusals = 0;
    let most = 0;
    while (mine()) {
        try {
            const id = await uploadFile(job.file, (progress) => {
                if (!mine()) return;
                // Something arrived since: the next drop is a new one.
                if (progress.loaded > most) {
                    [wait, refusals] = [FIRST_WAIT, 0];
                    most = progress.loaded;
                }
                change(key, { progress });
            }, job.stop.signal, job.to, job.company);
            if (mine()) change(key, { state: 'sent', id });
            break;
        } catch (error) {
            if (!mine()) break;
            if (error instanceof Dropped && error.answered) refusals += 1;
            if (!(error instanceof Dropped) || refusals >= REFUSALS) {
                change(key, { state: 'failed', error: error instanceof Error ? error.message : 'The upload failed.', again: !(error instanceof Refused) });
                break;
            }
            change(key, { state: 'waiting' });
            await pause(wait, job.stop.signal);
            wait = Math.min(wait * 2, LONGEST_WAIT);
            if (mine()) change(key, { state: 'sending' });
        }
    }
    next();
}

/** Wait `time`, or until the device is online again or the upload is stopped. */
function pause(time: number, signal: AbortSignal): Promise<void> {
    return new Promise((resolve) => {
        const over = () => {
            clearTimeout(timer);
            window.removeEventListener('online', over);
            signal.removeEventListener('abort', over);
            resolve();
        };
        const timer = setTimeout(over, time);
        window.addEventListener('online', over);
        signal.addEventListener('abort', over);
    });
}

/** Those the page at `path` shows itself, in the company it is for. */
export const uploadsAt = (all: readonly Upload[], path: string, company: string | null) => all.filter((upload) => upload.home === path && upload.company === company);
/** The others, which the panel shows. */
export const uploadsElsewhere = (all: readonly Upload[], path: string, company: string | null) => all.filter((upload) => upload.home !== path || upload.company !== company);

/** Closing the tab stops them, so the browser asks first. */
export function askBeforeLeaving(event: BeforeUnloadEvent): void {
    if (uploads.some(isActive)) event.preventDefault();
}

/** What the panel says when it is closed. */
export function summary(shown: readonly Upload[]): string {
    const active = shown.filter(isActive);
    const failed = shown.filter(({ state }) => state === 'failed').length;
    if (failed > 0) return failed === 1 ? '1 file was not sent' : `${failed} files were not sent`;
    if (active.length === 0) return shown.length === 1 ? '1 file sent' : `${shown.length} files sent`;
    if (active.every(({ state }) => state !== 'sending')) return 'Waiting for the connection';
    const [loaded, total] = active.reduce(([a, b], { progress }) => [a + progress.loaded, b + progress.total], [0, 0]);
    return `Sending ${active.length === 1 ? '1 file' : `${active.length} files`} · ${Math.floor((loaded / Math.max(total, 1)) * 100)}%`;
}
