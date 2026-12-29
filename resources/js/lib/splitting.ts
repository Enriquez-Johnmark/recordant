/** Splitting one scan that holds several papers (W14.4, D-249; src/splitting.rs). */

/** A page of the scan: whether a Document begins on it, and whether it goes in none. */
export type ScanPage = { page: number; starts: boolean; out: boolean };

/** The pages of one Document, with those left out of it where they stand. */
export type Part = { pages: ScanPage[]; kept: number[] };

/** `1-4,6` as the server writes it. */
export function readPages(written: string): number[] {
    return written.split(',').flatMap((piece) => {
        const [first = 0, last = first] = piece.split('-').map(Number);
        return Array.from({ length: last - first + 1 }, (_, n) => first + n);
    });
}

/** The same the other way. */
export function writePages(pages: number[]): string {
    return runs(pages).map(([first, last]) => (first === last ? String(first) : `${first}-${last}`)).join(',');
}

/** "pages 1 to 4 and 6", as `Pages::said` has it for the Activity log. */
export function pagesSaid(pages: number[]): string {
    const said = runs(pages).map(([first, last]) => {
        if (first === last) return String(first);
        return last - first === 1 ? `${first} and ${last}` : `${first} to ${last}`;
    });
    const word = pages.length === 1 ? 'page' : 'pages';
    const last = said.pop() ?? '';
    return said.length === 0 ? `${word} ${last}` : `${word} ${said.join(', ')} and ${last}`;
}

function runs(pages: number[]): [number, number][] {
    const found: [number, number][] = [];
    for (const page of pages) {
        const run = found.at(-1);
        if (run && run[1] + 1 === page) run[1] = page;
        else found.push([page, page]);
    }
    return found;
}

/** What the split starts from: the papers that were found, or one with every page. */
export function startFrom(papers: string[], count: number): ScanPage[] {
    const found = papers.map(readPages);
    const starts = new Set(found.map((pages) => pages[0]));
    const kept = new Set(found.flat());
    return Array.from({ length: count }, (_, n) => {
        const page = n + 1;
        return { page, starts: page === 1 || starts.has(page), out: found.length > 0 && !kept.has(page) };
    });
}

/** The Documents that come of it. One whose pages are all left out is none. */
export function partsOf(pages: ScanPage[]): Part[] {
    const parts: Part[] = [];
    for (const page of pages) {
        const part = parts.at(-1);
        if (part && !page.starts) part.pages.push(page);
        else parts.push({ pages: [page], kept: [] });
    }
    return parts.map((part) => ({ ...part, kept: part.pages.filter((page) => !page.out).map((page) => page.page) }));
}
