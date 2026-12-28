// The Reports page (W10.7, D-232): how many Documents there are of each type,
// what expires, what waits in the Inbox and which checklists are not complete.
// Each counts what the reader can open, and the page says that in the same
// words to everyone (D-056). Which report it is lives in the address.
import { Head, Link, router, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { CsvExport } from '@/components/csv-export';
import { PageTabs } from '@/components/page-tabs';
import { useProjectWord } from '@/components/project-parts';
import { ListPages } from '@/components/record-list';
import { StatusLabel } from '@/components/status-label';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatCount, formatDay, formatTime } from '@/lib/format';
import { type Ages, type Expiring, type Missing, type OfType, reportQuery, type Shown, TABS, there, untilThen, type Waiting, waited, type When, WHEN } from '@/lib/reports';
import type { SharedProps } from '@/types';

const link = 'rounded-sm font-medium break-words underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring';

/** What each report says of itself, and when it has no lines. */
function words(report: Shown['report'], everyone: boolean, many: string) {
    return {
        types: { title: 'Documents by type', says: 'Filed Documents of each type.', none: 'No Documents are filed yet.' },
        expiring: { title: 'What expires', says: 'Documents by their expiry date, the nearest to today first.', none: 'Nothing expires in this time.' },
        inbox: {
            title: 'Waiting in the Inbox',
            says: everyone ? 'Files that everyone sent and nobody filed yet, the oldest first.' : 'Files you sent and did not file yet, the oldest first.',
            none: 'Nothing waits to be filed.',
        },
        missing: {
            title: 'Missing Documents',
            says: `Contacts and ${many} whose checklist is not complete. A type is there when a linked Document of it has an Official Version and has not expired.`,
            none: `Every checklist is complete, or none is given yet.`,
        },
    }[report];
}

export default function Index({ shown, everyone }: { shown: Shown; everyone: boolean }) {
    const { can } = usePage<SharedProps>().props.auth;
    const { many } = useProjectWord();
    const { report, when, page, per_page: perPage, total } = shown;
    const { title, says, none } = words(report, everyone, many);
    const address = (to: { when?: When; page?: number }) => `/reports${reportQuery({ report, when, ...to })}`;

    return (
        <CompanyLayout>
            <Head title={`${title} – Reports`} />
            <h1 className="text-2xl font-semibold tracking-tight">Reports</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">Each report counts only what you can open, as it is now.</p>
            <PageTabs label="Reports" tabs={TABS} current={`/reports${reportQuery({ report })}`} />

            <section aria-labelledby="report-title" className="mt-6 rounded-lg border bg-card">
                <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3 px-5 py-4 sm:px-6">
                    <div className="min-w-0 basis-72 grow">
                        <h2 id="report-title" className="text-base font-semibold">{title}</h2>
                        <p className="mt-0.5 max-w-prose text-sm text-muted-foreground">{says}</p>
                    </div>
                    {/* The key takes what one report's export said away with it. */}
                    {can.export && shown.lines.length > 0 && <CsvExport key={address({})} url={`/reports/export${reportQuery({ report, when })}`} />}
                </div>
                {report === 'expiring' && (
                    <div className="grid max-w-64 gap-1.5 px-5 pb-4 sm:px-6">
                        <Label htmlFor="when">Expires</Label>
                        <Select value={when} onValueChange={(value) => router.get(address({ when: value as When }), {}, { preserveState: true, preserveScroll: true })}>
                            <SelectTrigger id="when" className="w-full"><SelectValue /></SelectTrigger>
                            <SelectContent>{WHEN.map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
                        </Select>
                    </div>
                )}
                {report === 'inbox' && total > 0 && <HowLong ages={shown.ages} />}
                {shown.lines.length === 0
                    ? <p className="border-t px-5 py-4 text-sm text-muted-foreground sm:px-6">{none}</p>
                    : <Lines shown={shown} title={title} />}
                {report !== 'types' && <ListPages page={page} perPage={perPage} shown={shown.lines.length} total={total} url={(to) => address({ page: to })} />}
            </section>
        </CompanyLayout>
    );
}

function Lines({ shown, title }: { shown: Shown; title: string }) {
    if (shown.report === 'types') return <Types lines={shown.lines} title={title} />;
    return (
        <ul aria-label={title} className="divide-y border-t">
            {shown.report === 'expiring' && shown.lines.map((line) => <Expires key={line.id} line={line} />)}
            {shown.report === 'inbox' && shown.lines.map((line) => <Waits key={line.id} line={line} />)}
            {shown.report === 'missing' && shown.lines.map((line) => <Misses key={line.id} line={line} />)}
        </ul>
    );
}

/** A number, quiet when it is none. */
function Count({ of }: { of: number }) {
    return <td className={`px-3 py-2.5 text-right tabular-nums ${of === 0 ? 'text-muted-foreground' : ''}`}>{formatCount(of)}</td>;
}

function Types({ lines, title }: { lines: OfType[]; title: string }) {
    return (
        <div className="relative overflow-x-auto border-t">
            <table className="w-full text-sm">
                <caption className="sr-only">{title}</caption>
                <thead className="bg-muted text-muted-foreground">
                    <tr className="border-b align-bottom *:px-3 *:py-2.5 *:text-right *:font-medium *:first:pl-5 *:last:pr-5 sm:*:first:pl-6 sm:*:last:pr-6">
                        <th scope="col" className="text-left!">Document type</th>
                        <th scope="col">Documents</th>
                        <th scope="col">No Official Version</th>
                        <th scope="col">Expired</th>
                    </tr>
                </thead>
                <tbody>
                    {lines.map(({ id, name, retired, documents, no_official: noOfficial, expired }) => (
                        <tr key={id} className="border-b last:border-0 *:first:pl-5 *:last:pr-5 sm:*:first:pl-6 sm:*:last:pr-6">
                            <th scope="row" className="py-2.5 pr-3 text-left font-medium break-words">{name}{retired && <span className="font-normal text-muted-foreground"> (retired)</span>}</th>
                            <Count of={documents} />
                            <Count of={noOfficial} />
                            <Count of={expired} />
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

/** One line of a list: what it is, more about it, and what matters beside it. */
function Line({ children, beside }: { children: ReactNode; beside: ReactNode }) {
    return (
        <li className="flex flex-wrap items-start justify-between gap-x-6 gap-y-2 px-5 py-3.5 text-sm sm:px-6">
            <div className="min-w-0 basis-72 grow">{children}</div>
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 tabular-nums">{beside}</div>
        </li>
    );
}

function More({ children }: { children: ReactNode }) {
    return <p className="mt-0.5 break-words text-muted-foreground">{children}</p>;
}

function Expires({ line }: { line: Expiring }) {
    return (
        <Line beside={<>
            {!line.official && <StatusLabel tone="neutral">No Official Version</StatusLabel>}
            <span>{formatDay(line.expiry_date)}</span>
            <StatusLabel tone="warn">{untilThen(line.days)}</StatusLabel>
        </>}>
            <Link href={`/documents/${line.id}`} className={link}>{line.title}</Link>
            <More>{[line.type_name, line.folder, line.reference].filter(Boolean).join(' · ')}</More>
        </Line>
    );
}

function Waits({ line }: { line: Waiting }) {
    return (
        <Line beside={<span className="font-medium">{waited(line.days)}</span>}>
            <Link href={`/inbox?item=${line.id}`} className={link}>{line.filename}</Link>
            <More>Sent by {line.sender}, {formatTime(line.sent_at)}</More>
        </Line>
    );
}

function Misses({ line }: { line: Missing }) {
    const { one } = useProjectWord();
    return (
        <Line beside={<span className="text-muted-foreground">{there(line)}</span>}>
            <Link href={`/${line.to}s/${line.id}`} className={link}>{line.name}</Link>
            <More>{line.to === 'project' ? one : 'Contact'} · {line.checklist}</More>
            {line.missing.length > 0 && <p className="mt-1 break-words">Missing: {line.missing.join(', ')}</p>}
            {line.expired.length > 0 && <p className="mt-1 break-words">Expired: {line.expired.join(', ')}</p>}
        </Line>
    );
}

/** How many files wait, by how long they have. */
function HowLong({ ages }: { ages: Ages }) {
    const parts = [['Today', ages.today], ['1 to 7 days', ages.week], ['8 to 30 days', ages.month], ['Longer', ages.longer]] as const;
    return (
        <dl className="grid grid-cols-2 gap-x-6 gap-y-3 px-5 pb-4 text-sm sm:max-w-xl sm:grid-cols-4 sm:px-6">
            {parts.map(([label, count]) => (
                <div key={label}>
                    <dt className="text-muted-foreground">{label}</dt>
                    <dd className="text-lg font-semibold tabular-nums">{formatCount(count)}</dd>
                </div>
            ))}
        </dl>
    );
}
