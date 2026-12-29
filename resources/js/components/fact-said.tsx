// What a Fact says, on which days, and the pages that say it (W14.12,
// D-222): on the page of a Contact's or a Project's Facts, and among what a
// search found (W14.18, D-246).
import { Link } from '@inertiajs/react';
import { StatusLabel } from '@/components/status-label';
import { closedLine, type Fact, pageLine, periodLine, valueLine } from '@/lib/facts';
import { formatDate } from '@/lib/format';

export function FactSaid({ fact, main = false }: { fact: Fact; main?: boolean }) {
    const closed = closedLine(fact);
    const period = periodLine(fact);
    return (
        <div className="min-w-0">
            <p className={main ? 'text-base font-medium break-words tabular-nums' : 'text-sm break-words tabular-nums'}>{valueLine(fact)}</p>
            <p className="mt-0.5 text-sm text-muted-foreground tabular-nums">{period ?? 'No days recorded'}</p>
            {closed && <p className="mt-0.5 text-sm text-muted-foreground">{closed}</p>}
            {!fact.stands && !closed && <div className="mt-1.5"><StatusLabel tone="warn">Check again: its Version is no longer Official</StatusLabel></div>}
            <ul className="mt-1.5 grid gap-0.5 text-sm">
                {fact.sources.map((source) => (
                    <li key={`${source.document} ${source.number} ${source.page}`} className="break-words">
                        <Link href={`/documents/${source.document}`} className="rounded-sm text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{source.title}</Link>
                        <span className="text-muted-foreground"> · {pageLine(source)}</span>
                    </li>
                ))}
            </ul>
            <p className="mt-1 text-xs text-muted-foreground">Recorded by {fact.recorded_by}, {formatDate(fact.recorded_at)}</p>
        </div>
    );
}
