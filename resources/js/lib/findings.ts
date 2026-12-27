// What was found on the pages of a file (W14.5, D-218): the number in a code,
// and line items. All of it is a proposal until someone confirms it.

export type FoundReference = { number: string; page: number; square: boolean };

export type FoundLines = {
    /** The number of the Version they are in. */
    version: number;
    state: 'proposed' | 'confirmed' | 'refused';
    by: string | null;
    /** Which lines these are, sent back with the answer. */
    found_in: number;
    lines: {
        page: number;
        columns: string[];
        amounts: number;
        rows: string[][];
        off: number[];
        /** What the total below them is called, and how it is written. */
        total: [string, string] | null;
        adds_up: boolean;
        more: boolean;
    };
};

export type Found = { reference: FoundReference | null; lines: FoundLines | null };

/** "the QR code on page 1". */
export function codeOn({ page, square }: FoundReference): string {
    return `the ${square ? 'QR code' : 'barcode'} on page ${page}`;
}

/** What is said of the amounts and the total below them. */
export function sumLine({ total, adds_up: addsUp }: FoundLines['lines']): string {
    if (!total) return 'No total was found below them, so nothing says whether all lines are here.';
    const [called, written] = total;
    const name = called === '' ? 'the total' : called;
    return addsUp ? `The amounts add up to ${name}, ${written}.` : `The amounts don’t add up to ${name}, ${written}.`;
}

/** The lines to look at again, as people count them; null when there is none. */
export function offLine(off: number[]): string | null {
    const [first, ...others] = off.map((line) => String(line + 1));
    if (first === undefined) return null;
    const last = others.pop();
    if (last === undefined) return `Check line ${first}: its quantity times its price is not its amount.`;
    if (others.length > 3) return `Check the ${off.length} marked lines: quantity times price is not the amount.`;
    return `Check lines ${[first, ...others].join(', ')} and ${last}: quantity times price is not the amount.`;
}
