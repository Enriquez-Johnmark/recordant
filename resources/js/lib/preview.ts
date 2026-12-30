// W3.6 (D-192): what a Document page says about how a file is shown.
import type { OriginalFile } from './document-page.ts';
import { formatCount } from './format.ts';

/** How far the server is with showing a Version (src/previews.rs). */
export type Preview = {
    /** How many pages the file has, and how many there are to see, from the first. */
    pages: number;
    ready: number;
    /** The file has more than is ever shown. */
    cut: boolean;
    /** Why the rest, or all of it, is not shown. */
    problem: Problem | null;
    /** Nothing more comes. */
    done: boolean;
    /** Its text is shown, not pictures. */
    text: boolean;
};

export type Problem = 'kind' | 'macros' | 'password' | 'unreadable' | 'too_large' | 'took_too_long';

/** Why nothing of a file is shown, and why the rest of one isn't. */
const REASONS: Record<Problem, { all: string; rest: string }> = {
    kind: { all: 'Files of this kind can’t be shown here.', rest: 'The rest can’t be shown here.' },
    macros: { all: 'This file holds macros, which are small programs, so it isn’t opened here.', rest: 'The rest can’t be shown here.' },
    password: { all: 'This file opens only with a password, so it can’t be shown here.', rest: 'The rest opens only with a password.' },
    unreadable: { all: 'This file couldn’t be read, so there is nothing to show. It may be damaged.', rest: 'The rest couldn’t be read.' },
    too_large: { all: 'This file is too large to show here.', rest: 'The rest is too large to show here.' },
    took_too_long: { all: 'This file took too long to prepare, so it can’t be shown here.', rest: 'The rest took too long to prepare.' },
};

type Shown = Pick<OriginalFile, 'preview' | 'unchecked'> & Partial<Pick<OriginalFile, 'checked' | 'unlock' | 'virus'>>;

/** A file whose pages are shown: a Version's, or one in the Inbox (W3.7). */
export type ShownFile = Shown & Pick<OriginalFile, 'name' | 'media_type'>;

/** Why we make nothing of the file, whatever kind it is (D-193, D-196); null when we do. */
export function never({ checked, unchecked, unlock }: Shown): string | null {
    if (checked?.sound === false) return 'This file is no longer exactly what was stored, so it isn’t shown.';
    if (unchecked === 'unfinished') return 'This file could not be checked completely, so it isn’t shown here.';
    if (unchecked === 'password' && unlock?.state !== 'ready') return REASONS.password.all;
    return null;
}

/**
 * What to say under what is shown, or in its place; null when all of it is
 * there. `waited`: it has been asked for a while and nothing came.
 */
export function previewNote(file: Shown, waited: boolean, mayDownload: boolean): string | null {
    const why = never(file);
    if (why) return why;
    const { preview, virus } = file;
    // What was made before the virus was known stays, and nothing more comes (D-257).
    if (virus && !preview?.done) return preview?.ready ? 'A virus was found in this file, so the rest isn’t shown.' : 'A virus was found in this file, so it isn’t shown.';
    const canDownload = mayDownload && !virus;
    const instead = (what: string) => (canDownload ? ` Download the file to see ${what}.` : '');
    if (!preview) {
        return waited ? `There is no preview yet.${instead('it')}` : 'The preview is being made. It is usually here within a minute.';
    }
    const { pages, ready, cut, problem, done, text } = preview;
    if (ready === 0) {
        if (problem) return REASONS[problem].all + instead('it');
        return waited ? `There is no preview yet.${instead('it')}` : 'The preview is being made. It is usually here within a minute.';
    }
    const first = `The first ${formatCount(ready)} of ${formatCount(pages)} pages are shown.`;
    if (problem) return `${first} ${REASONS[problem].rest}${instead('the rest')}`;
    if (!done) return `${formatCount(ready)} of ${formatCount(pages)} pages are ready. The rest will follow.`;
    if (!cut) return null;
    return (text ? 'Only the start of this file is shown.' : first) + instead('the rest');
}

/** Whether to ask the server again soon. */
export function comes(file: Shown): boolean {
    return !never(file) && !file.virus && !file.preview?.done;
}
