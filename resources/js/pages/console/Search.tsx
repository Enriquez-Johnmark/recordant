// The staff console's Search page (W4.7, D-205): how many searches there were,
// how many found nothing or took long, and how much text there is, beside the
// limits that would call for a search engine of its own (D-064). Nothing here
// says what anyone searched for: that is kept nowhere (D-067).
import { Head } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { StatusLabel } from '@/components/status-label';
import ConsoleLayout from '@/layouts/ConsoleLayout';
import { formatCount, formatDay, formatSize } from '@/lib/format';
import { type Counts, share, type Trigger, triggerLabel, verdict, type Watched } from '@/lib/search-watch';

type Props = { watched: Watched; enough: number; most_text: number };

export default function Search({ watched, enough, most_text }: Props) {
    const { last_week, week_before, days, companies } = watched;
    return (
        <ConsoleLayout>
            <Head title="Search" />
            <header>
                <h1 className="text-2xl font-semibold tracking-tight">Search</h1>
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                    {verdict(watched)} What people search for is kept nowhere; these are counts alone.
                </p>
            </header>

            <section aria-labelledby="limits" className="mt-8">
                <h2 id="limits" className="text-base font-semibold">Limits</h2>
                <Table head={['Measure', 'State', 'Last 7 days', '7 days before']} numeric={[2, 3]}>
                    <Limit name="Took over 1.5 seconds" limit="5% of searches" trigger={watched.slow}
                        now={share(last_week.over_1500_ms, last_week.searches)} before={share(week_before.over_1500_ms, week_before.searches)} />
                    <Limit name="Found nothing" limit="10% of searches" trigger={watched.nothing}
                        now={share(last_week.found_nothing, last_week.searches)} before={share(week_before.found_nothing, week_before.searches)} />
                    <Limit name="Text to search" limit={formatSize(most_text)} trigger={watched.text}
                        now={watched.text_bytes === null ? 'Not measured' : formatSize(watched.text_bytes)} before="" />
                </Table>
                <p className="mt-2 max-w-prose text-xs text-muted-foreground">
                    The first two are passed after two weeks in a row, each with at least {formatCount(enough)} searches. Today is not in them yet.
                </p>
            </section>

            <section aria-labelledby="companies" className="mt-8">
                <h2 id="companies" className="text-base font-semibold">Companies, last 14 days and today</h2>
                {companies.length === 0
                    ? <p className="mt-3 max-w-prose rounded-lg border bg-card p-5 text-sm text-muted-foreground">Nobody has searched yet, and no text was measured. A company shows here from its first search or its first night.</p>
                    : (
                        <Table head={['Company', 'Searches', 'Found nothing', 'Over 0.5\u00a0s', 'Over 1.5\u00a0s', 'Text']} numeric={[1, 2, 3, 4, 5]}>
                            {companies.map((company) => (
                                <Row key={company.id} name={company.name} counts={company}>
                                    <td className="px-2.5 py-2.5 sm:px-4 text-right tabular-nums whitespace-nowrap">{company.text_bytes === null ? '–' : formatSize(company.text_bytes)}</td>
                                </Row>
                            ))}
                        </Table>
                    )}
            </section>

            <section aria-labelledby="days" className="mt-8">
                <h2 id="days" className="text-base font-semibold">Day by day</h2>
                <Table head={['Day', 'Searches', 'Found nothing', 'Over 0.5\u00a0s', 'Over 1.5\u00a0s']} numeric={[1, 2, 3, 4]}>
                    {days.map((day, at) => <Row key={day.day} name={at === 0 ? `${formatDay(day.day)}, so far` : formatDay(day.day)} counts={day} />)}
                </Table>
            </section>
        </ConsoleLayout>
    );
}

function Table({ head, numeric, children }: { head: string[]; numeric: number[]; children: ReactNode }) {
    return (
        // It fits a phone with the usual numbers, and scrolls when it does not.
        <div className="mt-3 overflow-x-auto rounded-lg border bg-card">
            <table className="w-full text-sm">
                <thead>
                    <tr className="border-b bg-muted text-xs text-muted-foreground">
                        {head.map((name, at) => (
                            <th key={name} scope="col" className={`px-2.5 py-2.5 align-bottom font-medium sm:px-4 ${name === 'Over 0.5\u00a0s' ? 'hidden sm:table-cell' : ''} ${numeric.includes(at) ? 'text-right' : 'text-left'}`}>{name}</th>
                        ))}
                    </tr>
                </thead>
                <tbody className="divide-y">{children}</tbody>
            </table>
        </div>
    );
}

function Limit({ name, now, before, limit, trigger }: { name: string; now: string; before: string; limit: string; trigger: Trigger }) {
    const { tone, text } = triggerLabel(trigger);
    return (
        <tr>
            <th scope="row" className="px-2.5 py-2.5 sm:px-4 text-left font-medium">
                {name}
                <span className="block text-xs font-normal text-muted-foreground">Limit: {limit}</span>
            </th>
            <td className="px-2.5 py-2.5 sm:px-4 whitespace-nowrap"><StatusLabel tone={tone}>{text}</StatusLabel></td>
            <td className="px-2.5 py-2.5 sm:px-4 text-right tabular-nums whitespace-nowrap">{now}</td>
            <td className="px-2.5 py-2.5 sm:px-4 text-right tabular-nums whitespace-nowrap">{before}</td>
        </tr>
    );
}

/** The counts of a day or a company; a share stands with its number. */
function Row({ name, counts, children }: { name: string; counts: Counts; children?: ReactNode }) {
    const part = (some: number, only = '') => (
        <td className={`px-2.5 py-2.5 sm:px-4 text-right tabular-nums whitespace-nowrap ${only}`}>
            {formatCount(some)}
            {some > 0 && ' '}{some > 0 && <span className="ml-0.5 hidden text-xs text-muted-foreground sm:inline">{share(some, counts.searches)}</span>}
        </td>
    );
    return (
        <tr>
            <th scope="row" className="px-2.5 py-2.5 sm:px-4 text-left font-medium">{name}</th>
            <td className="px-2.5 py-2.5 sm:px-4 text-right tabular-nums">{formatCount(counts.searches)}</td>
            {part(counts.found_nothing)}
            {part(counts.over_500_ms, 'hidden sm:table-cell')}
            {part(counts.over_1500_ms)}
            {children}
        </tr>
    );
}
