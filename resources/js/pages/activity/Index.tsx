// The Activity page (W5.4, D-162): who did what across the company, newest
// first, for its admins. One line always says that Confidential folders the
// admin cannot open are not in it, whether or not there are any, and nothing
// counts the entries (D-056). The filters and the place in the list live in
// the address. The export takes exactly what the filters find; it needs the
// password again and is itself an entry.
import { Head, Link, router, usePage } from '@inertiajs/react';
import { ChevronLeft, ChevronRight, CircleAlert, CircleCheck, Download, ListFilter, X } from 'lucide-react';
import { type FormEvent, type ReactNode, useId, useRef, useState } from 'react';
import { EntryTime, EntryWords } from '@/components/entry-words';
import { FieldError } from '@/components/field-error';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import CompanyLayout from '@/layouts/CompanyLayout';
import {
    aboutIn,
    type ActiveFilter,
    activeFilters,
    type ActivityItem,
    type ActivityPage,
    activityQuery,
    dayProblem,
    exportRefusal,
    fileName,
    type Filters,
    filtersOf,
} from '@/lib/activity';
import { companyHeaders } from '@/lib/company';
import { firstErrors, xsrfToken } from '@/lib/webauthn';
import type { SharedProps } from '@/types';

/** A Select cannot hold an empty value, so "any" stands for none. */
const ANY = 'any';

export default function Index(page: ActivityPage) {
    const { entries } = page;
    const { props: { auth }, url } = usePage<SharedProps>();
    const about = aboutIn(url);
    const active = activeFilters(page);
    const list = useRef<HTMLHeadingElement>(null);
    const applied = { ...filtersOf(page.asked), about };

    /** The newest entries with these filters changed. */
    function show(changes: Partial<Filters> & { about?: string | null }, then?: () => void) {
        router.get(`/activity${activityQuery({ ...applied, ...changes })}`, {}, {
            preserveState: true,
            preserveScroll: true,
            ...(then ? { onSuccess: then } : {}),
        });
    }

    // A removed filter's button goes with it, so focus moves to the list.
    const toList = () => list.current?.focus();
    const remove = ({ clears }: ActiveFilter) => show({ [clears]: '' }, toList);
    const clearAll = () => router.get('/activity', {}, { preserveState: true, preserveScroll: true, onSuccess: toList });

    return (
        <CompanyLayout>
            <Head title="Activity" />

            <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-4">
                <div className="max-w-prose min-w-0 flex-1 basis-80">
                    <h1 className="text-2xl font-semibold tracking-tight">Activity</h1>
                    <p className="mt-1 text-sm text-muted-foreground">
                        Who did what in {auth.company?.name}, newest first, in Manila time. Activity in Confidential folders you can’t open is not shown.
                    </p>
                </div>
                {auth.can.export && entries.length > 0 && <Export query={activityQuery(applied)} filtered={active.length > 0} />}
            </div>

            <section aria-labelledby="entries-title" className="@container mt-6 rounded-lg border bg-card">
                <h2 id="entries-title" ref={list} tabIndex={-1} className="sr-only">Entries</h2>
                <FilterForm page={page} onApply={show} />

                {active.length > 0 && (
                    <ul aria-label="Filters in use" className="flex flex-wrap items-center gap-2 border-t px-5 py-3 sm:px-6">
                        {active.map((filter) => (
                            <li key={filter.clears} className="max-w-full">
                                <button type="button" onClick={() => remove(filter)}
                                    className="inline-flex max-w-full items-center gap-1.5 rounded-full border border-input bg-card py-1 pr-2 pl-3 text-xs font-medium transition-colors hover:bg-accent focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-ring">
                                    <span className="sr-only">Remove filter: </span>
                                    <span className="truncate">{filter.label}</span>
                                    <X className="size-3.5 shrink-0 text-muted-foreground" aria-hidden />
                                </button>
                            </li>
                        ))}
                        <li><Button variant="ghost" size="xs" onClick={clearAll}>Clear all filters</Button></li>
                    </ul>
                )}

                {entries.length === 0 ? <Nothing filtered={active.length > 0} /> : (
                    <>
                        <Rows entries={entries} narrow={about === null ? (id) => show({ about: id }, toList) : null} />
                        <Stack entries={entries} narrow={about === null ? (id) => show({ about: id }, toList) : null} />
                        <Pages page={page} to={(place) => `/activity${activityQuery({ ...applied, ...place })}`} />
                    </>
                )}
            </section>
        </CompanyLayout>
    );
}

function Nothing({ filtered }: { filtered: boolean }) {
    return (
        <div className="border-t p-5 sm:p-6">
            <h3 className="text-base font-semibold">{filtered ? 'Nothing matches these filters' : 'Nothing has happened yet'}</h3>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                {filtered
                    ? 'Remove one of the filters above, or clear them all to see everything.'
                    : 'Uploads, changes to Documents and Folders, and who opened what are listed here as people work.'}
            </p>
        </div>
    );
}

/** A filter with its label above it. */
function Filter({ id, label, error, children }: { id: string; label: string; error?: string | undefined; children: ReactNode }) {
    return (
        <div className="grid min-w-0 content-start gap-1.5 *:min-w-0">
            <Label htmlFor={id}>{label}</Label>
            {children}
            <FieldError message={error} />
        </div>
    );
}

/** Person and kind apply as soon as they are chosen; days with Enter or the button. */
function FilterForm({ page: { asked, people, kinds }, onApply }: { page: ActivityPage; onApply: (changes: Filters) => void }) {
    const [form, setForm] = useState(() => filtersOf(asked));
    const [applied, setApplied] = useState(asked);
    const [problem, setProblem] = useState<string | null>(null);
    const id = useId();

    // A new list came back: the form shows what is applied to it.
    if (applied !== asked) {
        setApplied(asked);
        setForm(filtersOf(asked));
        setProblem(null);
    }

    function apply(next: Filters) {
        setForm(next);
        const wrong = dayProblem(next);
        setProblem(wrong);
        if (wrong === null) onApply(next);
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        apply(form);
    }

    const choice = (key: 'person' | 'kind', label: string, any: string, options: { value: string; label: string }[]) => (
        <Filter id={`${id}-${key}`} label={label}>
            <Select value={form[key] || ANY} onValueChange={(value) => apply({ ...form, [key]: value === ANY ? '' : value })}>
                <SelectTrigger id={`${id}-${key}`} className="w-full"><SelectValue /></SelectTrigger>
                <SelectContent>
                    <SelectItem value={ANY}>{any}</SelectItem>
                    {options.map((option) => <SelectItem key={option.value} value={option.value}>{option.label}</SelectItem>)}
                </SelectContent>
            </Select>
        </Filter>
    );
    const day = (key: 'from' | 'to', label: string, error?: string) => (
        <Filter id={`${id}-${key}`} label={label} error={error}>
            <Input id={`${id}-${key}`} type="date" min="1900-01-01" max="2100-12-31" value={form[key]} aria-invalid={error ? true : undefined}
                onChange={(e) => setForm((now) => ({ ...now, [key]: e.target.value }))} />
        </Filter>
    );

    return (
        <form onSubmit={submit} noValidate aria-label="Filter activity" className="px-5 py-4 sm:px-6">
            <div className="grid grid-cols-2 items-start gap-3 @3xl:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_9.5rem_9.5rem_auto]">
                <div className="col-span-2 @md:col-span-1">{choice('person', 'Person', 'Anyone', people.map((each) => ({ value: String(each.id), label: each.name })))}</div>
                <div className="col-span-2 @md:col-span-1">{choice('kind', 'What', 'Everything', kinds)}</div>
                {day('from', 'From')}
                {day('to', 'To', problem ?? undefined)}
                {/* In line with the fields, whose labels are above them. */}
                <div className="col-span-2 @3xl:col-span-1 @3xl:pt-5"><Button type="submit" variant="outline">Apply</Button></div>
            </div>
        </form>
    );
}

type Narrow = ((id: string) => void) | null;

/** What an entry is about, and the way to everything else about it. */
function AboutIt({ about, narrow }: { about: NonNullable<ActivityItem['about']>; narrow: Narrow }) {
    return (
        <span className="flex min-w-0 items-start gap-1">
            {about.href === null ? <span className="min-w-0 break-words">{about.name}</span> : (
                <Link href={about.href} className="min-w-0 rounded-sm font-medium break-words underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{about.name}</Link>
            )}
            {narrow && (
                <Button type="button" variant="ghost" size="icon-xs" className="-my-0.5 shrink-0 text-muted-foreground" title="Everything about this" onClick={() => narrow(about.id)}>
                    <ListFilter aria-hidden /><span className="sr-only">Everything about {about.name}</span>
                </Button>
            )}
        </span>
    );
}

/** The list as a table, where there is room for one. */
function Rows({ entries, narrow }: { entries: ActivityItem[]; narrow: Narrow }) {
    return (
        <div className="relative hidden overflow-x-auto border-t @2xl:block">
            <table className="w-full text-sm">
                <caption className="sr-only">Activity, newest first</caption>
                <thead className="bg-muted text-left text-muted-foreground">
                    <tr className="border-b *:h-10 *:px-3 *:font-medium *:first:pl-5 *:last:pr-5 sm:*:first:pl-6 sm:*:last:pr-6">
                        <th scope="col">When</th>
                        <th scope="col">What happened</th>
                        <th scope="col">About</th>
                    </tr>
                </thead>
                <tbody>
                    {entries.map((entry) => (
                        <tr key={entry.id} className="border-b align-top transition-colors last:border-0 hover:bg-muted/50">
                            <td className="w-px py-3 pr-3 pl-5 whitespace-nowrap text-muted-foreground tabular-nums sm:pl-6"><EntryTime at={entry.at} /></td>
                            <td className="px-3 py-3"><div className="max-w-prose"><EntryWords told={entry} /></div></td>
                            <td className="w-[32%] py-3 pr-5 pl-3 sm:pr-6">{entry.about && <AboutIt about={entry.about} narrow={narrow} />}</td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

/** The same list on a narrow screen. */
function Stack({ entries, narrow }: { entries: ActivityItem[]; narrow: Narrow }) {
    return (
        <ol aria-label="Activity, newest first" className="divide-y border-t @2xl:hidden">
            {entries.map((entry) => (
                <li key={entry.id} className="grid gap-1.5 px-5 py-4 text-sm sm:px-6">
                    <div className="min-w-0"><EntryWords told={entry} /></div>
                    {entry.about && <AboutIt about={entry.about} narrow={narrow} />}
                    <p className="text-xs text-muted-foreground tabular-nums"><EntryTime at={entry.at} /></p>
                </li>
            ))}
        </ol>
    );
}

function Pages({ page: { older, newer }, to }: { page: ActivityPage; to: (place: { before?: string; after?: string }) => string }) {
    if (older === null && newer === null) return null;
    return (
        <nav aria-label="Pages of the list" className="flex justify-end gap-2 border-t px-5 py-3 sm:px-6">
            <Step href={newer && to({ after: newer })}><ChevronLeft aria-hidden />Newer</Step>
            <Step href={older && to({ before: older })}>Older<ChevronRight aria-hidden /></Step>
        </nav>
    );
}

function Step({ href, children }: { href: string | null; children: ReactNode }) {
    if (href === null) return <Button variant="outline" size="sm" disabled>{children}</Button>;
    return <Button variant="outline" size="sm" asChild><Link href={href} preserveState>{children}</Link></Button>;
}

/** The button for a CSV of every entry the filters find, and what became of it. */
function Export({ query, filtered }: { query: string; filtered: boolean }) {
    const reentry = useReentry();
    const [busy, setBusy] = useState(false);
    const [result, setResult] = useState<{ made: boolean; says: string } | null>(null);

    async function make() {
        setBusy(true);
        setResult(null);
        try {
            const answer = await fetch(`/activity/export${query}`, {
                method: 'POST',
                credentials: 'same-origin',
                headers: { Accept: 'application/json', 'X-XSRF-TOKEN': xsrfToken(), ...companyHeaders() },
            });
            if (answer.ok) {
                save(await answer.blob(), fileName(answer.headers.get('content-disposition')));
                setResult({ made: true, says: 'Exported. The Activity log keeps a record of this export.' });
                router.reload({ only: ['entries', 'older', 'newer'] });
                return;
            }
            const detail: unknown = await answer.json().catch(() => null);
            const errors = firstErrors(detail);
            if (!reentry.askIfNeeded(errors, () => void make())) setResult({ made: false, says: exportRefusal(answer.status, detail, errors) });
        } catch {
            setResult({ made: false, says: exportRefusal(0, null, {}) });
        } finally {
            setBusy(false);
        }
    }

    const Icon = result?.made ? CircleCheck : CircleAlert;
    return (
        <>
            <Button type="button" variant="outline" disabled={busy} onClick={() => void make()}>
                <Download aria-hidden /> {busy ? 'Exporting…' : filtered ? 'Export these as CSV' : 'Export as CSV'}
            </Button>
            <output aria-live="polite" className={result ? 'block w-full' : 'sr-only'}>
                {result && (
                    <p className={`flex items-start gap-2 rounded-md border px-4 py-3 text-sm ${result.made ? 'border-ok/25 bg-ok-soft text-ok' : 'border-destructive/25 bg-danger-soft text-destructive'}`}>
                        <Icon className="mt-0.5 size-4 shrink-0" aria-hidden />{result.says}
                    </p>
                )}
            </output>
            {reentry.dialog}
        </>
    );
}

/** Hand the browser a file to save. */
function save(file: Blob, name: string) {
    const url = URL.createObjectURL(file);
    const link = document.createElement('a');
    link.href = url;
    link.download = name;
    link.click();
    URL.revokeObjectURL(url);
}
