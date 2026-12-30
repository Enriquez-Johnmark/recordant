// The Documents tab of the Folders page (W2.13, D-158): the Documents filed
// in the chosen Folder, with their filters, order and pages. All three live
// in the address, so Back, a bookmark and a shared link show the same list.
// Type and order apply as soon as they are chosen; what is typed applies
// with Enter or the button. Someone with View is told whether a Document has
// an Official Version and nothing else: the server sends no more.
import { Link, router } from '@inertiajs/react';
import { cn } from 'cn';
import { ArrowDown, ArrowUp, ArrowUpDown, ChevronLeft, ChevronRight, SlidersHorizontal, X } from 'lucide-react';
import { type FormEvent, type ReactNode, useId, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { SavedFilters } from '@/components/saved-filters';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import {
    activeFilters,
    type ActiveFilter,
    type Asked,
    askedOrder,
    type AskedKey,
    type DocumentsPanel,
    FIELD_KEYS,
    filterForm,
    type FilterForm,
    filterProblems,
    hasRange,
    headerOrder,
    hiddenInUse,
    type Listed,
    listUrl,
    ORDERS,
    orderValue,
    PAPER,
    paging,
    type SortKey,
    standing,
    totalLine,
} from '@/lib/folder-list';
import type { TreeRow } from '@/lib/folders';
import { formatAmount, formatDay } from '@/lib/format';
import { CURRENCIES } from '@/lib/document-types';
import { SENSITIVITIES } from '@/lib/sensitivity';
import type { TypeField } from '@/types';

/** A Select cannot hold an empty value, so "any" stands for none. */
const ANY = 'any';

export function FolderDocuments({ folder, panel }: { folder: TreeRow; panel: DocumentsPanel }) {
    const { asked, documents, order, total } = panel;
    const active = activeFilters(panel);
    const summary = useRef<HTMLParagraphElement>(null);

    /** The list with these changes, from its first page. */
    function show(changes: Partial<Record<keyof Asked, string | null>>, then?: () => void) {
        router.get(listUrl(folder.id, { ...asked, page: null, ...changes }), {}, {
            preserveState: true,
            preserveScroll: true,
            ...(then ? { onSuccess: then } : {}),
        });
    }

    function remove(filter: ActiveFilter) {
        // Its button goes with it, so focus moves to what the list now holds.
        show(Object.fromEntries(filter.clears.map((key) => [key, null])), () => summary.current?.focus());
    }

    function clearAll() {
        router.get(listUrl(folder.id, { sort: asked.sort, direction: asked.direction }), {}, {
            preserveState: true,
            preserveScroll: true,
            onSuccess: () => summary.current?.focus(),
        });
    }

    // An empty Folder has nothing to filter or sort.
    if (total === 0 && active.length === 0) {
        return (
            <div className="p-5 sm:p-6">
                <h3 className="text-base font-semibold">No Documents filed here yet</h3>
                {folder.level === 'view' ? (
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">Documents appear here once someone files them into this Folder.</p>
                ) : (
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        Upload a file to the <Link href="/inbox" className="font-medium text-primary underline-offset-4 hover:underline">Inbox</Link>, then
                        choose this Folder when you file it.
                    </p>
                )}
            </div>
        );
    }

    return (
        <div className="@container">
            <div className="border-b px-5 py-3 sm:px-6">
                <SavedFilters folder={folder.id} panel={panel} />
            </div>
            <Filters panel={panel} onApply={show} />

            <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3 border-t px-5 py-3 sm:px-6">
                <p ref={summary} tabIndex={-1} aria-live="polite" className="rounded-sm text-sm font-medium tabular-nums outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50">
                    {totalLine(total, active.length > 0)}
                </p>
                <SortBy value={orderValue(order)} onChange={(value) => show(askedOrder(value))} />
                {active.length > 0 && (
                    <ul aria-label="Filters in use" className="flex w-full flex-wrap items-center gap-2">
                        {active.map((filter) => (
                            <li key={filter.clears[0] ?? filter.label} className="max-w-full">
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
            </div>

            {total === 0 ? (
                <div className="border-t p-5 sm:p-6">
                    <h3 className="text-base font-semibold">No Document matches these filters</h3>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">Remove one of the filters above, or clear them all to see what is filed here.</p>
                </div>
            ) : (
                <>
                    <Rows documents={documents} order={order} onSort={(by) => show(askedOrder(headerOrder(order, by)))} />
                    <Stack documents={documents} order={order} />
                    <Pages folder={folder.id} panel={panel} />
                </>
            )}
        </div>
    );
}

function SortBy({ value, onChange }: { value: string; onChange: (value: string) => void }) {
    return (
        <div className="flex items-center gap-2">
            <Label htmlFor="sort-by" className="shrink-0 text-muted-foreground">Sort by</Label>
            <Select value={value} onValueChange={onChange}>
                <SelectTrigger id="sort-by" size="sm" className="w-52"><SelectValue /></SelectTrigger>
                <SelectContent>
                    {ORDERS.map((order) => <SelectItem key={order.value} value={order.value}>{order.label}</SelectItem>)}
                </SelectContent>
            </Select>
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

function Filters({ panel, onApply }: { panel: DocumentsPanel; onApply: (changes: Partial<Record<AskedKey, string | null>>) => void }) {
    const { asked, fields, types } = panel;
    const [form, setForm] = useState<FilterForm>(() => filterForm(asked, fields));
    const [applied, setApplied] = useState(asked);
    const [more, setMore] = useState(() => hiddenInUse(asked));
    const [problems, setProblems] = useState<Partial<Record<AskedKey, string>>>({});
    const id = useId();

    // A new list came back: the form shows what is applied to it.
    if (applied !== asked) {
        setApplied(asked);
        setForm(filterForm(asked, fields));
        setProblems({});
    }

    const set = (key: AskedKey, value: string) => setForm((now) => ({ ...now, [key]: value }));
    const noField = Object.fromEntries(FIELD_KEYS.map((key) => [key, ''])) as Record<typeof FIELD_KEYS[number], string>;

    function apply(next: FilterForm) {
        const wrong = filterProblems(next, fields);
        setProblems(wrong);
        if (Object.keys(wrong).length === 0) {
            onApply(next);
        } else {
            setMore(true);
        }
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        apply(form);
    }

    function chooseType(value: string) {
        // The old type's field goes with it.
        const next = { ...form, type: value === ANY ? '' : value, ...noField };
        setForm(next);
        apply(next);
    }

    const day = (key: AskedKey, label: string) => (
        <Filter id={`${id}-${key}`} label={label}>
            <Input id={`${id}-${key}`} type="date" min="1900-01-01" max="2100-12-31" value={form[key]} onChange={(e) => set(key, e.target.value)} />
        </Filter>
    );
    const choice = (key: AskedKey, label: string, any: string, options: readonly { value: string; label: string }[]) => (
        <Filter id={`${id}-${key}`} label={label}>
            <Select value={form[key] || ANY} onValueChange={(value) => set(key, value === ANY ? '' : value)}>
                <SelectTrigger id={`${id}-${key}`} className="w-full"><SelectValue /></SelectTrigger>
                <SelectContent>
                    <SelectItem value={ANY}>{any}</SelectItem>
                    {options.map((option) => <SelectItem key={option.value} value={option.value}>{option.label}</SelectItem>)}
                </SelectContent>
            </Select>
        </Filter>
    );
    const number = (key: AskedKey, label: string, placeholder = '0.00') => (
        <Filter id={`${id}-${key}`} label={label} error={problems[key]}>
            <Input id={`${id}-${key}`} inputMode="decimal" placeholder={placeholder} className="tabular-nums" value={form[key]}
                aria-invalid={problems[key] ? true : undefined} onChange={(e) => set(key, e.target.value)} />
        </Filter>
    );
    const currency = (key: AskedKey, label: string) => choice(key, label, 'Default (PHP)', CURRENCIES.map((each) => ({ value: each, label: each })));
    const field = fields.find((each) => each.id === form.field);
    const end = (key: 'value_from' | 'value_to', label: string) => (field?.kind === 'date' ? day(key, label) : number(key, label, field?.kind === 'amount' ? '0.00' : '0'));

    return (
        <form onSubmit={submit} noValidate aria-label="Filter Documents" className="px-5 py-4 sm:px-6">
            <div className="grid grid-cols-2 items-end gap-3 @2xl:grid-cols-[minmax(0,1fr)_9.5rem_9.5rem_auto]">
                <div className="col-span-2 @2xl:col-span-1">
                    <Filter id={`${id}-type`} label="Type">
                        <Select value={form.type || ANY} onValueChange={chooseType}>
                            <SelectTrigger id={`${id}-type`} className="w-full"><SelectValue /></SelectTrigger>
                            <SelectContent>
                                <SelectItem value={ANY}>Any type</SelectItem>
                                {types.map((type) => <SelectItem key={type.id} value={type.id}>{type.retired ? `${type.name} (retired)` : type.name}</SelectItem>)}
                            </SelectContent>
                        </Select>
                    </Filter>
                </div>
                {day('dated_from', 'Dated from')}
                {day('dated_to', 'Dated to')}
                <div className="col-span-2 flex gap-2 @2xl:col-span-1">
                    {/* With more filters open, their own button at the end applies them all. */}
                    {!more && <Button type="submit" variant="outline">Apply</Button>}
                    <Button type="button" variant="ghost" aria-expanded={more} aria-controls={`${id}-more`} onClick={() => setMore((now) => !now)}>
                        <SlidersHorizontal aria-hidden /> {more ? 'Fewer filters' : 'More filters'}
                    </Button>
                </div>
            </div>

            <div id={`${id}-more`} hidden={!more} className="mt-4 border-t pt-4">
                <div className="grid grid-cols-2 gap-x-3 gap-y-4 @2xl:grid-cols-4">
                    {day('expires_from', 'Expires from')}
                    {day('expires_to', 'Expires to')}
                    {day('event_from', 'Event from')}
                    {day('event_to', 'Event to')}
                    {number('amount_from', 'Amount from')}
                    {number('amount_to', 'Amount to')}
                    {currency('currency', 'Currency')}
                    <Filter id={`${id}-reference`} label="Reference has">
                        <Input id={`${id}-reference`} maxLength={255} autoComplete="off" value={form.reference} onChange={(e) => set('reference', e.target.value)} />
                    </Filter>
                    {choice('expired', 'Expired', 'Either', [{ value: 'yes', label: 'Expired' }, { value: 'no', label: 'Not expired' }])}
                    <Filter id={`${id}-expires_within`} label="Expires within (days)" error={problems.expires_within}>
                        <Input id={`${id}-expires_within`} inputMode="numeric" placeholder="60" className="tabular-nums" value={form.expires_within}
                            aria-invalid={problems.expires_within ? true : undefined} onChange={(e) => set('expires_within', e.target.value)} />
                    </Filter>
                    {choice('official', 'Official version', 'Either', [{ value: 'yes', label: 'Has one' }, { value: 'no', label: 'None' }])}
                    {choice('sensitivity', 'Sensitivity', 'Any', [...SENSITIVITIES, { value: 'unset', label: 'Not recorded' }])}
                    {choice('paper', 'Paper original', 'Any', [{ value: 'kept', label: PAPER.kept }, { value: 'none', label: PAPER.none }, { value: 'unset', label: PAPER.unset }])}
                </div>
                {asked.type === null || fields.length === 0 ? (
                    <p className="mt-4 text-xs text-muted-foreground">
                        {asked.type === null ? 'Choose a type to filter by one of its own fields too.' : 'This type has no fields of its own to filter by.'}
                    </p>
                ) : (
                    <div className="mt-4 grid grid-cols-2 gap-x-3 gap-y-4 @2xl:grid-cols-4">
                        <div className="col-span-2 @2xl:col-span-1"><Filter id={`${id}-field`} label="A field of this type">
                            <Select value={form.field || ANY} onValueChange={(value) => setForm((now) => ({ ...now, ...noField, field: value === ANY ? '' : value }))}>
                                <SelectTrigger id={`${id}-field`} className="w-full"><SelectValue /></SelectTrigger>
                                <SelectContent>
                                    <SelectItem value={ANY}>Any</SelectItem>
                                    {fields.map((each) => <SelectItem key={each.id} value={each.id}>{each.retired ? `${each.label} (retired)` : each.label}</SelectItem>)}
                                </SelectContent>
                            </Select>
                        </Filter></div>
                        {field && hasRange(field) && (
                            <>
                                {end('value_from', `${field.label} from`)}
                                {end('value_to', `${field.label} to`)}
                                {field.kind === 'amount' && currency('value_currency', `Currency of ${field.label}`)}
                            </>
                        )}
                        {field && !hasRange(field) && (
                            <div className="col-span-2">
                                <Filter id={`${id}-value`} label={`${field.label} is exactly`}>
                                    <FieldValue id={`${id}-value`} field={field} value={form.value} onValue={(value) => set('value', value)} />
                                </Filter>
                            </div>
                        )}
                    </div>
                )}
                <Button type="submit" className="mt-4">Apply filters</Button>
            </div>
        </form>
    );
}

/** The value to find in a field with no range: text, a choice, or yes or no. */
function FieldValue({ id, field, value, onValue }: { id: string; field: TypeField; value: string; onValue: (value: string) => void }) {
    if (field.kind === 'text') {
        return <Input id={id} value={value} autoComplete="off" maxLength={500} onChange={(e) => onValue(e.target.value)} />;
    }
    const options = field.kind === 'choice' ? field.options.map((option) => ({ value: option, label: option })) : [{ value: 'yes', label: 'Yes' }, { value: 'no', label: 'No' }];
    return (
        <Select value={value} onValueChange={onValue}>
            <SelectTrigger id={id} className="w-full"><SelectValue placeholder="Choose" /></SelectTrigger>
            <SelectContent>
                {options.map((option) => <SelectItem key={option.value} value={option.value}>{option.label}</SelectItem>)}
            </SelectContent>
        </Select>
    );
}

const COLUMNS = [
    { label: 'Title', by: 'title' },
    { label: 'Type', by: null },
    { label: 'Document date', by: 'document_date' },
    { label: 'Amount', by: 'amount' },
    { label: 'Status', by: null },
] as const;

/** The list as a table, where there is room for one. */
function Rows({ documents, order, onSort }: { documents: Listed[]; order: DocumentsPanel['order']; onSort: (by: 'title' | 'document_date' | 'amount') => void }) {
    return (
        <div className="relative hidden overflow-x-auto border-t @2xl:block">
            <table className="w-full text-sm">
                <caption className="sr-only">Documents in this Folder, {ORDERS.find((each) => each.value === orderValue(order))?.label}</caption>
                <thead className="bg-muted text-left">
                    <tr className="border-b">
                        {COLUMNS.map(({ label, by }) => {
                            const leads = by !== null && order.by === by;
                            const Icon = !leads ? ArrowUpDown : order.descending ? ArrowDown : ArrowUp;
                            return (
                                <th key={label} scope="col" aria-sort={leads ? (order.descending ? 'descending' : 'ascending') : undefined}
                                    className={cn('h-10 px-3 font-medium whitespace-nowrap text-muted-foreground first:pl-5 last:pr-5 sm:first:pl-6 sm:last:pr-6', by === 'amount' && 'text-right')}>
                                    {by === null ? label : (
                                        <button type="button" onClick={() => onSort(by)}
                                            className={cn('-mx-1.5 inline-flex items-center gap-1 rounded px-1.5 py-1 transition-colors hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring',
                                                by === 'amount' && 'flex-row-reverse', leads && 'text-foreground')}>
                                            {label}
                                            <Icon className={cn('size-3.5', !leads && 'opacity-50')} aria-hidden />
                                        </button>
                                    )}
                                </th>
                            );
                        })}
                    </tr>
                </thead>
                <tbody>
                    {documents.map((row) => (
                        <tr key={row.id} className="border-b align-top transition-colors last:border-0 hover:bg-muted/50">
                            <td className="min-w-48 py-3 pr-3 pl-5 sm:pl-6"><Name row={row} by={order.by} /></td>
                            <td className="min-w-36 px-3 py-3 break-words">{row.type_name}</td>
                            <td className="px-3 py-3 whitespace-nowrap tabular-nums">{row.document_date ? formatDay(row.document_date) : <Blank />}</td>
                            <td className="px-3 py-3 text-right whitespace-nowrap tabular-nums">{row.amount && row.currency ? formatAmount(row.amount, row.currency) : <Blank />}</td>
                            <td className="py-3 pr-5 pl-3 sm:pr-6"><Standing row={row} /></td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

/** The same list on a narrow screen: each Document's facts under its title. */
function Stack({ documents, order }: { documents: Listed[]; order: DocumentsPanel['order'] }) {
    return (
        <ul aria-label="Documents in this Folder" className="divide-y border-t @2xl:hidden">
            {documents.map((row) => (
                <li key={row.id} className="grid gap-2 px-5 py-4 text-sm sm:px-6">
                    <Name row={row} by={order.by} />
                    <p className="text-muted-foreground">
                        {row.type_name}
                        {row.document_date && <> · <span className="whitespace-nowrap tabular-nums">{formatDay(row.document_date)}</span></>}
                        {row.amount && row.currency && <> · <span className="whitespace-nowrap tabular-nums">{formatAmount(row.amount, row.currency)}</span></>}
                    </p>
                    <Standing row={row} inline />
                </li>
            ))}
        </ul>
    );
}

/** Nothing recorded, said once and quietly. */
function Blank() {
    return <span className="text-muted-foreground"><span aria-hidden>–</span><span className="sr-only">Not recorded</span></span>;
}

function Name({ row, by }: { row: Listed; by: SortKey }) {
    // The date a list is in order of is shown, though it has no column.
    const day = by === 'expiry_date' && row.expiry_date ? `Expires ${formatDay(row.expiry_date)}`
        : by === 'event_date' && row.event_date ? `Event ${formatDay(row.event_date)}` : null;
    return (
        <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                <Link href={`/documents/${row.id}`} className="min-w-0 rounded-sm font-medium wrap-anywhere underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{row.title}</Link>
                {row.expired && <StatusLabel tone="warn">Expired</StatusLabel>}
            </div>
            {row.reference && <p className="mt-0.5 font-mono text-[0.8125rem] break-all text-muted-foreground">{row.reference}</p>}
            {day && <p className="mt-0.5 text-xs text-muted-foreground tabular-nums">{day}</p>}
        </div>
    );
}

function Standing({ row, inline = false }: { row: Listed; inline?: boolean }) {
    const { label, draft } = standing(row);
    return (
        <div className={inline ? 'flex flex-wrap items-center gap-x-2 gap-y-1' : 'grid justify-items-start gap-1'}>
            <StatusLabel tone={row.official ? 'ok' : 'neutral'}>{label}</StatusLabel>
            {draft && <span className="text-xs text-muted-foreground">{draft}</span>}
        </div>
    );
}

function Pages({ folder, panel }: { folder: string; panel: DocumentsPanel }) {
    const { pages, line } = paging(panel);
    if (pages === 1) return null;
    const to = (page: number) => listUrl(folder, { ...panel.asked, page });
    const step = (label: string, page: number, icon: ReactNode, after = false) => {
        const content = <>{!after && icon}{label}{after && icon}</>;
        return page < 1 || page > pages
            ? <Button variant="outline" size="sm" disabled>{content}</Button>
            : <Button variant="outline" size="sm" asChild><Link href={to(page)} preserveState>{content}</Link></Button>;
    };
    return (
        <nav aria-label="Pages of the list" className="flex flex-wrap items-center justify-between gap-3 border-t px-5 py-3 sm:px-6">
            <p className="text-sm text-muted-foreground tabular-nums">{line}<span className="sr-only">, page {panel.page} of {pages}</span></p>
            <div className="flex gap-2">
                {step('Previous', panel.page - 1, <ChevronLeft aria-hidden />)}
                {step('Next', panel.page + 1, <ChevronRight aria-hidden />, true)}
            </div>
        </nav>
    );
}
