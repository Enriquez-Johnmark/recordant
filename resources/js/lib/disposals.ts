// What the pages of disposals say (W11.3, D-237).
import { formatCount, formatDate, formatDay } from './format.ts';
import { type Rule, ruleLine } from './retention.ts';

/** The most Documents of one disposal, as the server has it. */
export const MOST = 100;

export type Summary = {
    id: string;
    state: 'prepared' | 'done' | 'cancelled';
    /** None once they left the company. */
    prepared_by: string | null;
    prepared_at: string;
    decided_by: string | null;
    decided_at: string | null;
    /** No other admin could approve it. */
    alone: boolean;
    documents: number;
};
export type Listed = { prepared: Summary[]; done: Summary[]; page: number; per_page: number; total: number };
export type Line = {
    id: string;
    /** None once it was erased from the Activity log. */
    title: string | null;
    folder: string | null;
    /** None when it can't be disposed of any more. */
    allowed: { type_name: string; rule: Rule; counted_from: string; until: string } | null;
    versions: { number: number; sha256: string; size: number }[];
};
export type Disposal = Summary & { lines: Line[]; may_approve: boolean; approvers: string[] };

export const documents = (many: number) => (many === 1 ? '1 Document' : `${formatCount(many)} Documents`);

const who = (name: string | null) => name ?? 'someone who left';

/** "Prepared by Maria Santos on Dec 29, 2026" */
export function preparedLine({ prepared_by: by, prepared_at: at }: Summary): string {
    return `Prepared by ${who(by)} on ${formatDate(at)}`;
}

/** "Approved by Jose Reyes on Dec 29, 2026"; also of one that was cancelled. */
export function decidedLine({ state, decided_by: by, decided_at: at }: Summary): string | null {
    return at === null ? null : `${state === 'done' ? 'Approved' : 'Cancelled'} by ${who(by)} on ${formatDate(at)}`;
}

/** Whether a second admin looked at it, for one that is done. */
export function secondLine(alone: boolean): string {
    return alone
        ? 'The same person prepared and approved it: no other admin managed all of its Folders at that time.'
        : 'One admin prepared it and another approved it.';
}

/** What whoever looks at one that waits can do about it. */
export function approvalLine({ lines, may_approve: may, approvers }: Pick<Disposal, 'lines' | 'may_approve' | 'approvers'>): string {
    if (lines.every((line) => line.allowed === null)) return 'Nothing in it can be disposed of any more. Cancel it.';
    if (!may) return `Another admin has to approve it: ${approvers.join(', ')}. They find it on this page; Recordant doesn’t tell them.`;
    return approvers.length === 0 ? 'No other admin manages all of its Folders, so you can approve it yourself. The certificate will say so.' : 'Approving deletes these Documents for good.';
}

/** "Was to be kept until Jan 5, 2021: 10 years from its expiry date" */
export function allowedLine({ rule, until }: NonNullable<Line['allowed']>, project: string): string {
    return `Was to be kept until ${formatDay(until)}: ${ruleLine(rule, project)}`;
}

/** The button that takes those over the longest. */
export const longestLabel = (total: number) => (total > MOST ? `Prepare the ${MOST} past the longest` : 'Prepare all of them');
