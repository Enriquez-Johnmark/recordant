// Importing many files at once (W15.4, D-220): what a person chose, a folder
// or ZIP files, and sending it, one file after the other, while they work on
// other pages. The server says which files are still to be sent, so choosing
// the same folder again carries on where an import stopped.
import { heard } from './answers.ts';
import { COMPANY_HEADER, companyHeaders } from './company.ts';
import { formatCount } from './format.ts';
import { asker, cancelUpload } from './uploader.ts';
import { sendUntilDone } from './uploads.ts';
import { entries } from './zip-reader.ts';

/** A file of the folder or the ZIP that was chosen. */
export type Chosen = {
    /** Within it, with "/" between the names. */
    path: string;
    size: number;
    open: () => Promise<File>;
};

export type Selection = {
    /** The name of the folder or the ZIP file. */
    name: string;
    files: Chosen[];
    /** How many files a computer keeps for itself were passed over. */
    passed: number;
};

export type Problem = { row: number | null; place: string; message: string };

export type Preview = {
    files: number;
    bytes: number;
    folders: string[];
    new_folders: number;
    left_out: [string, 'empty' | 'too_large'][];
    all_left_out: number;
    without_details: number;
    problems: Problem[];
    all_problems: number;
};

export type ToSend = { number: number; path: string; size: number };

/** An import as its page shows it. */
export type Import = {
    id: string;
    started_at: string;
    folder_id: string | null;
    folder_name: string | null;
    open: boolean;
    files: number;
    to_send: number;
    not_sent: number;
    left_out: number;
    checking: number;
    held: number;
    refused: number;
    inbox: number;
    filed: number;
};

/** One in the list of them. */
export type Listed = Pick<Import, 'id' | 'started_at' | 'folder_name' | 'open' | 'files' | 'to_send' | 'checking'>;

export type Became = { number: number; path: string; state: string; reason: string | null; document: string | null };

/** What is asked for: the server checks it, and then starts it. */
export type Asked = {
    folder: string;
    document_type: string;
    files: { path: string; size: number }[];
    details: string | null;
    day_first: boolean;
};

/** Files a computer or a program keeps for itself, which nobody files. */
function ownFile(path: string): boolean {
    const names = path.split('/');
    const name = names.at(-1) ?? '';
    return names.includes('__MACOSX') || ['.ds_store', 'thumbs.db', 'desktop.ini'].includes(name.toLowerCase()) || name.startsWith('~$') || name.startsWith('._');
}

/** Two ways to write ñ look the same: a Mac's file names have the other one. */
const plain = (text: string) => text.normalize('NFC');
/** How a path is compared, as the server keeps it. */
const same = (path: string) => plain(path).split('/').map((name) => name.trim()).filter((name) => name !== '' && name !== '.').join('/').toLowerCase();

/** The one folder that everything is in is what was chosen, not a part of it. */
function withoutTop(files: Chosen[]): { top: string | null; files: Chosen[] } {
    const [first, ...rest] = files[0]?.path.split('/') ?? [];
    const top = rest.length > 0 && files.every(({ path }) => path.startsWith(`${first}/`)) ? (first ?? null) : null;
    return { top, files: top === null ? files : files.map((file) => ({ ...file, path: file.path.slice(top.length + 1) })) };
}

function selected(name: string, all: Chosen[]): Selection {
    const mine = all.map((file) => ({ ...file, path: plain(file.path) })).filter(({ path }) => !ownFile(path));
    const { top, files } = withoutTop(mine);
    return { name: top ?? name, files, passed: all.length - mine.length };
}

/** What is in a folder chosen on the computer. */
export function fromFolder(files: Iterable<File>): Selection {
    return selected('The folder', Array.from(files, (file) => ({ path: file.webkitRelativePath || file.name, size: file.size, open: () => Promise.resolve(file) })));
}

/** What is in ZIP files: a large folder of a cloud drive comes as several. */
export async function fromZips(zips: Iterable<File>, most: number): Promise<Selection> {
    const all: Chosen[] = [];
    let name = '';
    for (const zip of zips) {
        name ||= zip.name;
        for (const { path, size, open } of await entries(zip, most)) {
            all.push({ path, size, open: async () => new File([await open()], path.split('/').at(-1) ?? path, { lastModified: zip.lastModified }) });
        }
    }
    return selected(name, all);
}

const cell = (text: string) => `"${text.replaceAll('"', '""')}"`;

/** A list of `files` to fill in, which Excel opens as UTF-8. */
export function detailsTemplate(files: readonly Chosen[], columns: readonly string[]): Blob {
    // A spreadsheet runs a cell that starts like a formula: "./" before the
    // path means the same file.
    const rows = files.map(({ path }) => cell(/^[=+\-@]/.test(path) ? `./${path}` : path) + ','.repeat(columns.length - 1));
    return new Blob([`\uFEFF${[columns.map(cell).join(','), ...rows].join('\r\n')}\r\n`], { type: 'text/csv;charset=utf-8' });
}

/** The text of the CSV file with the details, whichever way ñ is written. */
export async function detailsOf(file: Blob): Promise<string> {
    let text: string;
    try {
        text = plain(new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer()));
    } catch {
        throw new Error('This CSV file is not saved as UTF-8. In Excel, use “Save as” and choose “CSV UTF-8”.');
    }
    if (text.trim() === '') throw new Error('This CSV file is empty.');
    return text;
}

const ask = <T,>(method: string, url: string, body?: unknown) => asker(companyHeaders(), null)<T>(method, url, body);
export const checkImport = (asked: Asked) => ask<Preview>('POST', '/imports/check', asked);
export const startImport = (asked: Asked) => ask<{ id: string; files: ToSend[] }>('POST', '/imports', asked);
export const stillToSend = (id: string) => ask<ToSend[]>('GET', `/imports/${id}/files`);

/** The import whose files this tab is sending. */
export type Sending = {
    readonly id: string;
    readonly company: string | null;
    readonly total: number;
    readonly sent: number;
    readonly state: 'sending' | 'waiting' | 'done';
    /** The files that did not go, with why. */
    readonly failed: readonly { path: string; why: string }[];
};

/** Files on their way at once: each asks the server three things and storage one. */
const AT_ONCE = 4;

let current: Sending | null = null;
let stop = new AbortController();
const listeners = new Set<() => void>();

export const currentImport = () => current;
export function onImport(listener: () => void): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
}
function show(changed: Sending | null): void {
    current = changed;
    for (const listener of listeners) listener();
}

let owner: number | null = null;
/** The person signed in now: another one's import stops. */
export function importBelongsTo(user: number | null): void {
    if (user === owner) return;
    owner = user;
    if (current) stopSending();
}

/** Closing the tab stops it, so the browser asks first. */
export function askBeforeStopping(event: BeforeUnloadEvent): void {
    if (current && current.state !== 'done') event.preventDefault();
}

/** Stop sending; what has arrived stays. */
export function stopSending(): void {
    stop.abort();
    show(null);
}

/**
 * Send those of `wanted` that are among `chosen`. Gives how many are not:
 * another folder was chosen, or a file has changed since.
 */
export function sendImport(id: string, wanted: readonly ToSend[], chosen: readonly Chosen[]): number {
    const byPath = new Map(chosen.map((file) => [same(file.path), file]));
    const work = wanted.flatMap((want) => {
        const file = byPath.get(same(want.path));
        return file && file.size === want.size ? [{ want, file }] : [];
    });
    if (work.length === 0) return wanted.length;
    stop.abort();
    const mine = new AbortController();
    stop = mine;
    const company = companyHeaders();
    show({ id, company: company[COMPANY_HEADER] ?? null, total: work.length, sent: 0, state: 'sending', failed: [] });
    const change = (how: (now: Sending) => Partial<Sending>) => {
        if (stop === mine && !mine.signal.aborted && current) show({ ...current, ...how(current) });
    };
    const queue = work.values();
    const sender = async () => {
        for (const { want, file } of queue) {
            if (mine.signal.aborted) return;
            let opened: File | null = null;
            const to = { url: `/imports/${id}/files/${want.number}` };
            try {
                opened = await file.open();
                await sendUntilDone(opened, to, company, mine.signal, (state) => change(() => ({ state })));
                change(({ sent }) => ({ sent: sent + 1 }));
            } catch (error) {
                // Stopped halfway: storage need not keep the beginning.
                if (opened && mine.signal.aborted) void cancelUpload(opened, to, company);
                change(({ failed }) => ({ failed: [...failed, { path: want.path, why: error instanceof Error ? error.message : 'It could not be sent.' }] }));
            }
        }
    };
    void Promise.all(Array.from({ length: AT_ONCE }, sender)).then(() => change(() => ({ state: 'done' })));
    return wanted.length - work.length;
}

/** "120 of 2,000 files sent". */
export function sendingLine({ sent, total, state, failed }: Sending): string {
    if (state === 'waiting') return `Waiting for the connection · ${formatCount(sent)} of ${formatCount(total)} files sent`;
    if (state === 'done' && failed.length > 0) return `${filesOf(failed.length)} ${failed.length === 1 ? 'was' : 'were'} not sent`;
    return `${formatCount(sent)} of ${formatCount(total)} files sent`;
}

export const filesOf = (count: number) => (count === 1 ? '1 file' : `${formatCount(count)} files`);

/** What became of a file, for its line in the report. */
export function becameLine({ state, reason }: Pick<Became, 'state' | 'reason'>): string {
    switch (state) {
        case 'left_out': return reason === 'empty' ? 'Left out: the file is empty.' : 'Left out: the file is too large.';
        case 'not_sent': return 'Not sent before the import ended.';
        case 'held': return 'Waits for an admin to decide.';
        case 'refused': return reason ? `Refused: ${heard(reason)}` : 'Refused.';
        case 'inbox': return 'Waits in the Inbox.';
        default: return 'Filed.';
    }
}

/** How far an import is, in a word. */
export function importState({ open, to_send, checking }: Pick<Import, 'open' | 'to_send' | 'checking'>): string {
    if (open && to_send > 0) return 'Not all sent';
    return checking > 0 ? 'Being checked' : 'Done';
}
