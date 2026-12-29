// What the pages say of how long Documents are kept (W11.1, D-236).
import { formatDay } from './format.ts';
import type { NamedHold } from './holds.ts';

export type CountFrom = 'document_date' | 'event_date' | 'expiry_date' | 'project_closed';
export type Rule = { years: number; from: CountFrom; source: string };
/** On a Document's page, for everyone who can open it. */
export type DocumentRetention = {
    /** None when its type has no rule. */
    rule: (Rule & { counted_from: string | null; still_open: boolean }) | null;
    longer: { until: string; reason: string; by: string | null } | null;
    /** The last day it is kept; none while nobody can say. */
    until: string | null;
    over: boolean;
};
export type Which = 'over' | 'no_day';
export type PastDocument = {
    id: string;
    title: string;
    type_name: string;
    folder: string;
    rule: Rule;
    counted_from: string | null;
    until: string | null;
    longer: string | null;
    holds: NamedHold[];
};
export type Shown = { which: Which; lines: PastDocument[]; page: number; per_page: number; total: number; rules: boolean };
/** Of something in Trash whose retention is not over. */
export type StillKept = { until: string | null };

/** The days a rule can count from, with what the company calls a Project. */
export function countFrom(project: string): { value: CountFrom; label: string }[] {
    return [
        { value: 'document_date', label: 'Document date' },
        { value: 'event_date', label: 'Event date' },
        { value: 'expiry_date', label: 'Expiry date' },
        { value: 'project_closed', label: `The day its ${project} closed` },
    ];
}

const DAYS = { document_date: 'its document date', event_date: 'its event date', expiry_date: 'its expiry date' };

const fromDay = (from: CountFrom, project: string) => (from === 'project_closed' ? `the day its ${project} closed` : DAYS[from]);

/** "10 years from its expiry date" */
export function ruleLine({ years, from }: Rule, project: string): string {
    return `${years === 1 ? '1 year' : `${years} years`} from ${fromDay(from, project)}`;
}

/** "Kept 10 years from its expiry date, Jan 5, 2021." */
export function countedLine(line: Pick<PastDocument, 'rule' | 'counted_from'>, project: string): string {
    const kept = `Kept ${ruleLine(line.rule, project)}`;
    return line.counted_from === null ? `${kept}.` : `${kept}, ${formatDay(line.counted_from)}.`;
}

/** What someone can do about a Document nobody can say the end of. */
export function missingLine(from: CountFrom, project: string): string {
    return from === 'project_closed'
        ? `It is linked to no ${project}, or to a closed one without an end date.`
        : `Its ${from.replace('_', ' ')} is not filled in.`;
}

/** The first line of the panel on a Document's page. */
export function untilLine({ rule, until, over }: DocumentRetention, project: string): string {
    if (until !== null) return over ? `Was to be kept until ${formatDay(until)}. That day has passed.` : `Kept until ${formatDay(until)}.`;
    if (rule === null) return 'Its type has no retention rule, so it is kept until someone deletes it.';
    if (rule.still_open) return `Its ${project} is still open, so the time has not started.`;
    return `Nobody can say until when. ${missingLine(rule.from, project)}`;
}

/** What an admin is told before they delete something whose time is not over. */
export function tooSoonLine({ until }: StillKept, project: string): string {
    return until === null
        ? `Its retention is not over: the day it counts from is not recorded, or its ${project} is still open.`
        : `Its retention is not over: it is to be kept until ${formatDay(until)}.`;
}

/** What follows `/retention` in the address of a page of it; the usual is left out. */
export function retentionUrl({ which, page = 1 }: { which: Which; page?: number }): string {
    const query = new URLSearchParams();
    if (which !== 'over') query.set('which', which);
    if (page > 1) query.set('page', String(page));
    const text = query.toString();
    return `/retention${text === '' ? '' : `?${text}`}`;
}

/** "There are 3 Documents ..." for each list, when it is empty. */
export function noneLine(which: Which, rules: boolean): string {
    if (!rules) return 'No Document type has a retention rule yet. An admin sets one on the Document types page.';
    return which === 'over' ? 'Nothing you manage is past its retention.' : 'Every Document you manage has the day its retention counts from.';
}
