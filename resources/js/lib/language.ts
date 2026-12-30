// The words on the page, in English or in Filipino (W15.9, D-253). Nobody
// writes these calls: pages are written in plain English, and the build puts
// one around each text of ours (`resources/filipino/`). A text without
// Filipino is shown in English.
import { cloneElement, createElement, Fragment, type ReactElement, type ReactNode } from 'react';

type Words = Readonly<Record<string, string | null>>;

const words = (): Words | undefined => (globalThis as { recordantWords?: Words }).recordantWords;

export const inFilipino = () => typeof document !== 'undefined' && document.documentElement?.lang === 'fil';

/** How days, months and numbers are written. */
export const locale = () => (inFilipino() ? 'fil-PH' : 'en-PH');

export function said(text: string): string {
    return words()?.[text] ?? text;
}

/** `text` with each `{0}` in place of a value. */
export function saidWith(text: string, values: readonly unknown[]): string {
    return said(text).replace(/\{(\d+)\}/g, (_, at: string) => {
        const value = values[Number(at)];
        return value === null || value === undefined ? String(value) : String(value as string | number);
    });
}

/**
 * A sentence with values, bold words and links in it. `whole` is the English
 * one as the page has it; `{2}` is its third part, and `<2>…</2>` that part
 * with other words in it.
 */
export function sentence(text: string, whole: ReactElement<{ children?: ReactNode }>): ReactNode {
    const translated = words()?.[text];
    if (!translated) return whole;
    const parts = [whole.props.children].flat(1);
    const [first, last] = [parts[0], parts.at(-1)];
    const made: ReactNode[] = [typeof first === 'string' && first.startsWith(' ') ? ' ' : ''];
    let end = 0;
    for (const match of translated.matchAll(/<(\d+)>(.*?)<\/\1>|\{(\d+)\}/g)) {
        made.push(translated.slice(end, match.index));
        const part = parts[Number(match[1] ?? match[3])];
        made.push(match[1] === undefined ? part : cloneElement(part as ReactElement, undefined, match[2]));
        end = match.index + match[0].length;
    }
    made.push(translated.slice(end), typeof last === 'string' && last.endsWith(' ') ? ' ' : '');
    return createElement(Fragment, null, ...made);
}
