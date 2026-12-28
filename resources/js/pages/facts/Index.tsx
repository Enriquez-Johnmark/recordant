// The Facts of a Contact or a Project (W14.12, W14.17, D-222): what the
// Documents say of it on a day, with the pages that say so. One line always
// says that only Documents the person can open are in it, whether or not
// there are others (D-056). The days are in the address. Company admins and
// whoever may export can also ask what was recorded by the end of a past day.
import { Head, Link, router } from '@inertiajs/react';
import { ArrowLeft } from 'lucide-react';
import { type FormEvent, type ReactNode, useState } from 'react';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import CompanyLayout from '@/layouts/CompanyLayout';
import { closedLine, type Fact, factsUrl, type NamedFacts, pageLine, periodLine, valueLine } from '@/lib/facts';
import { formatDate, formatDay } from '@/lib/format';
import type { LinkTo } from '@/lib/links';

type Props = {
    record: { to: LinkTo; id: string; name: string };
    facts: NamedFacts[];
    /** There are more than one page shows. */
    more: boolean;
    /** The day asked about. */
    on: string;
    /** As it was recorded by the end of this day; null for now. */
    known: string | null;
    /** The day in Manila. */
    today: string;
    looks_back: boolean;
};

export default function Index({ record, facts, more, on, known, today, looks_back: looksBack }: Props) {
    const day = on === today ? 'today' : `on ${formatDay(on)}`;
    return (
        <CompanyLayout>
            <Head title={`Facts, ${record.name}`} />

            <Link href={factsUrl(record).replace(/\/facts$/, '')} className="inline-flex max-w-full items-center gap-x-1 rounded-sm text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
                <ArrowLeft className="size-3.5 shrink-0" aria-hidden /><span className="sr-only">Back to </span><span className="min-w-0 break-words">{record.name}</span>
            </Link>
            <h1 className="mt-2 text-2xl font-semibold tracking-tight break-words">Facts about {record.name}</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">What its Documents say, and on which page. Only Documents you can open are counted here. To add one, open the Document that says it.</p>

            {/* Started anew when the address has other days. */}
            <Days key={`${on} ${known}`} {...{ record, on, known, today, looksBack }} />

            <section aria-labelledby="facts-title" className="mt-6 rounded-lg border bg-card">
                <h2 id="facts-title" className="p-5 text-base font-semibold sm:px-6">
                    True {day}{known && <span className="font-normal text-muted-foreground">, as recorded by the end of {formatDay(known)}</span>}
                </h2>
                {facts.length === 0
                    ? <p className="border-t px-5 py-8 text-sm text-muted-foreground sm:px-6">{known ? 'Nothing was recorded by then.' : 'Nothing is recorded yet.'}</p>
                    : <ul className="divide-y border-t">{facts.map((named) => <Named key={named.name} named={named} day={day} />)}</ul>}
            </section>
            {more && <p className="mt-4 text-sm text-muted-foreground">There are more Facts than one page shows.</p>}
        </CompanyLayout>
    );
}

function Days({ record, on, known, today, looksBack }: { record: Props['record']; on: string; known: string | null; today: string; looksBack: boolean }) {
    const [typed, setTyped] = useState({ on, known: known ?? '' });

    function show(event: FormEvent) {
        event.preventDefault();
        router.get(factsUrl(record), {
            ...(typed.on && typed.on !== today ? { on: typed.on } : {}),
            ...(typed.known ? { known: typed.known } : {}),
        }, { preserveScroll: true });
    }

    return (
        <form onSubmit={show} noValidate className="mt-6 flex flex-wrap items-end gap-4">
            <div className="grid gap-1.5">
                <Label htmlFor="on">True on</Label>
                <Input id="on" type="date" min="1900-01-01" max="2100-12-31" value={typed.on} className="w-44" onChange={(e) => setTyped({ ...typed, on: e.target.value })} />
            </div>
            {looksBack && (
                <div className="grid gap-1.5">
                    <Label htmlFor="known">As recorded by (optional)</Label>
                    <Input id="known" type="date" min="1900-01-01" max={today} value={typed.known} className="w-44" onChange={(e) => setTyped({ ...typed, known: e.target.value })} />
                </div>
            )}
            <Button type="submit" variant="outline">Show</Button>
            {(on !== today || known) && <Button asChild variant="ghost"><Link href={factsUrl(record)}>Back to today</Link></Button>}
        </form>
    );
}

function Named({ named, day }: { named: NamedFacts; day: string }) {
    const { name, then, others } = named;
    return (
        <li className="grid gap-x-6 gap-y-2 px-5 py-4 sm:grid-cols-[minmax(0,14rem)_minmax(0,1fr)] sm:px-6">
            <h3 className="text-sm break-words text-muted-foreground">{name}</h3>
            <div className="grid min-w-0 gap-4">
                {then.length === 0 && <p className="text-sm text-muted-foreground">Nothing is recorded as true {day}.</p>}
                {then.map((fact) => <One key={fact.id} fact={fact} main />)}
                {others.length > 0 && (
                    <details className="text-sm" open={then.length === 0}>
                        <summary className="w-fit cursor-pointer rounded-sm font-medium text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">
                            {others.every((fact) => fact.closed_as === null) ? 'Other days' : 'Other days and changes'}
                        </summary>
                        <div className="mt-3 grid gap-4">{others.map((fact) => <One key={fact.id} fact={fact} />)}</div>
                    </details>
                )}
            </div>
        </li>
    );
}

function One({ fact, main = false }: { fact: Fact; main?: boolean }): ReactNode {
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
