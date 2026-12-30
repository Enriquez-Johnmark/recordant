// Importing Contacts from a CSV file (W6.1, D-163): the file is checked by
// the server, which keeps nothing of it, and sent again to be imported.
import { answered } from './answers.ts';
import { companyHeaders } from './company.ts';
import type { Card } from './contacts.ts';
import { formatCount } from './format.ts';
import { firstErrors, xsrfToken } from './webauthn.ts';

export type Problem = { row: number; column: string; message: string };

export type AlreadyThere = {
    row: number;
    name: string;
    tin_of: string | null;
    tin_row: number | null;
    name_of: string | null;
    name_row: number | null;
};

export type Preview = {
    rows: number;
    problems: Problem[];
    already_there: AlreadyThere[];
    sample: (Card & { row: number })[];
};

/** Why a row is taken to be there already. */
export function whyThere({ tin_of, tin_row, name_of, name_row }: AlreadyThere): string {
    const reasons: string[] = [];
    if (name_of !== null) reasons.push(`A Contact is already named “${name_of}”.`);
    else if (name_row !== null) reasons.push(`Row ${name_row} has the same name.`);
    if (tin_of !== null) reasons.push(`“${tin_of}” already has this TIN.`);
    else if (tin_row !== null) reasons.push(`Row ${tin_row} has the same TIN.`);
    return reasons.join(' ');
}

/** How many Contacts come in with this choice for those already there. */
export function toImport({ rows, already_there }: Preview, choice: 'skip' | 'add' | ''): number {
    return choice === 'skip' ? rows - already_there.length : rows;
}

/** "3 of 1,000 rows have something to put right". */
export function problemLine({ rows, problems }: Preview): string {
    const wrong = new Set(problems.map(({ row }) => row)).size;
    return `${formatCount(wrong)} of ${rows === 1 ? '1 row' : `${formatCount(rows)} rows`} ${wrong === 1 ? 'has' : 'have'} something to put right`;
}

/** An empty file with the headings, which Excel opens as UTF-8. */
export function templateUrl(columns: readonly string[]): string {
    return `data:text/csv;charset=utf-8,${encodeURIComponent(`\uFEFF${columns.join(',')}\r\n`)}`;
}

/** What `file` holds, or an error that says why it cannot be read. */
export async function checkFile(file: File): Promise<Preview> {
    const body = new FormData();
    body.set('file', file);
    const response = await fetch('/contacts/import/check', {
        method: 'POST',
        credentials: 'same-origin',
        headers: { Accept: 'application/json', 'X-XSRF-TOKEN': xsrfToken(), ...companyHeaders() },
        body,
    }).catch(() => {
        // Also what a browser says when the file was saved again meanwhile.
        throw new Error('The file could not be sent. Choose it again.');
    });
    if (response.ok) return answered(await response.json() as Preview);
    const detail: unknown = answered(await response.json().catch(() => null));
    const said = (detail as { message?: unknown } | null)?.message;
    throw new Error(firstErrors(detail).file ?? (typeof said === 'string' && said ? said : `The server answered ${response.status}.`));
}
