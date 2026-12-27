// What the Export page says of each export (W9.6, D-212).
import { formatCount, formatTime, formatSize } from './format.ts';

export type CompanyExport = {
    id: string;
    by: string;
    /** Whether the reader asked for it, who alone can download it. */
    mine: boolean;
    asked_at: string;
    state: 'waiting' | 'running' | 'ready' | 'over' | 'failed' | 'withdrawn';
    size_bytes: number | null;
    documents: number | null;
    files: number | null;
    problems: number | null;
    until: string | null;
};

export const inTheWorks = (one: CompanyExport) => one.state === 'waiting' || one.state === 'running';

export function whatBecame(one: CompanyExport): string {
    switch (one.state) {
        case 'waiting':
            return 'It will start soon.';
        case 'running':
            return 'It is being made. You can close this page.';
        case 'failed':
            return "It couldn't be made. Try again, or write to us if it happens twice.";
        case 'withdrawn':
            return 'Something in it was erased afterwards, so it can no longer be downloaded. Make a new one.';
        case 'over':
            return `${contents(one)} It can no longer be downloaded.`;
        case 'ready':
            return `${contents(one)}${missing(one.problems ?? 0)} ${one.mine ? 'You' : one.by} can download it until ${formatTime(one.until ?? '')}.`;
    }
}

function contents({ documents, files, size_bytes }: CompanyExport): string {
    return `${count(documents ?? 0, 'Document')} and ${count(files ?? 0, 'file')}, ${formatSize(size_bytes ?? 0)}.`;
}

const count = (many: number, of: string) => `${formatCount(many)} ${of}${many === 1 ? '' : 's'}`;

function missing(files: number): string {
    if (files === 0) return '';
    return ` ${count(files, 'file')} ${files === 1 ? 'is' : 'are'} missing or not as stored: manifest.json in it says which, and we have been told.`;
}
