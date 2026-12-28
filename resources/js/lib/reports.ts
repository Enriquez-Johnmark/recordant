// Reports (W10.7, D-232): what the server sends, and what the screen says.
import { formatCount } from './format.ts';

export type Name = 'types' | 'expiring' | 'inbox' | 'missing';
export type When = '30' | '60' | '90' | 'passed';

export type OfType = { id: string; name: string; retired: boolean; documents: number; no_official: number; expired: number };
export type Expiring = {
    id: string;
    title: string;
    type_name: string;
    folder: string;
    reference: string | null;
    expiry_date: string;
    days: number;
    official: boolean;
};
export type Waiting = { id: string; filename: string; sender: string; sent_at: string; days: number };
export type Ages = { today: number; week: number; month: number; longer: number };
export type Missing = { to: 'contact' | 'project'; id: string; name: string; checklist: string; types: number; missing: string[]; expired: string[] };

export type Shown = { when: When; page: number; per_page: number; total: number } & (
    | { report: 'types'; lines: OfType[] }
    | { report: 'expiring'; lines: Expiring[] }
    | { report: 'inbox'; ages: Ages; lines: Waiting[] }
    | { report: 'missing'; lines: Missing[] }
);

/** What follows `/reports` in the address of a page of one; the usual is left out. */
export function reportQuery({ report, when = '30', page = 1 }: { report: Name; when?: When; page?: number }): string {
    const query = new URLSearchParams();
    if (report !== 'types') query.set('report', report);
    if (report === 'expiring' && when !== '30') query.set('when', when);
    if (page > 1) query.set('page', String(page));
    const text = query.toString();
    return text === '' ? '' : `?${text}`;
}

export const TABS = (['types', 'expiring', 'inbox', 'missing'] as const).map((report) => ({
    href: `/reports${reportQuery({ report })}`,
    label: { types: 'By type', expiring: 'Expiring', inbox: 'Inbox', missing: 'Missing' }[report],
}));

export const WHEN: { value: When; label: string }[] = [
    { value: '30', label: 'In the next 30 days' },
    { value: '60', label: 'In the next 60 days' },
    { value: '90', label: 'In the next 90 days' },
    { value: 'passed', label: 'Already expired' },
];

const days = (count: number) => (count === 1 ? '1 day' : `${formatCount(count)} days`);

/** How far off a Document's last day is. */
export function untilThen(count: number): string {
    if (count === 0) return 'Today';
    return count > 0 ? `In ${days(count)}` : `${days(-count)} ago`;
}

/** How long a file has waited to be filed. */
export function waited(count: number): string {
    return count <= 0 ? 'Since today' : days(count);
}

/** "2 of 5 there", as on the page of its Contact or Project. */
export function there({ types, missing, expired }: Missing): string {
    return `${types - missing.length - expired.length} of ${types} there`;
}
