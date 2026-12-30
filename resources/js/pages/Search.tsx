// The Search page (W4.6, D-204): Documents by the words in their details and
// in the text of their files. The form is posted and answered on this page,
// so what someone types is in no address (D-067). A choice from a list
// applies at once; what is typed applies with Enter or a button. Results and
// counts hold only what the person can open, and nothing says there is more.
import { Head, Link, router } from '@inertiajs/react';
import { SlidersHorizontal } from 'lucide-react';
import { type FormEvent, type RefObject, useId, useRef, useState } from 'react';
import { ContactPicker } from '@/components/contact-picker';
import { FactSaid } from '@/components/fact-said';
import { Field, wrong } from '@/components/form-field';
import { useProjectWord } from '@/components/project-parts';
import { ListPages } from '@/components/record-list';
import { RecordPicker } from '@/components/record-picker';
import { SearchBox } from '@/components/search-box';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import CompanyLayout from '@/layouts/CompanyLayout';
import { CURRENCIES } from '@/lib/document-types';
import { type Fact, factsUrl } from '@/lib/facts';
import { standing } from '@/lib/folder-list';
import { type FoundProject, projectChoices } from '@/lib/links';
import { alsoLine, type Answer, type Choice, choiceLabel, detailsLine, factsTitle, type FoundFacts, formOf, inUse, placeOf, problemsOf, type Result, resultLine, type SearchForm, type Snippet, SORTS, STATUSES, toSend, withoutFilters } from '@/lib/search';

/** A Select cannot hold an empty value, so "any" stands for none. */
const ANY = 'any';

type Props = {
    /** None until something was searched for. */
    answer: Answer | null;
    /** The Facts that were found with it; null when none were looked for. */
    facts: FoundFacts | null;
    /** What the filters offer until then. */
    types: Choice[];
    folders: Choice[];
    /** The names of the Contact and the Project asked for. */
    contact: string | null;
    project: string | null;
    /** Whether older Versions can be looked in: only by someone who contributes somewhere. */
    history: boolean;
    per_page: number;
};

export default function Search(props: Props) {
    const { answer } = props;
    const { many } = useProjectWord();
    const [form, setForm] = useState<SearchForm>(() => formOf(answer?.asked ?? null));
    const [applied, setApplied] = useState(answer);
    /** Counts the answers, so that the boxes that keep what is typed start again. */
    const [answers, setAnswers] = useState(0);
    const [problems, setProblems] = useState<ReturnType<typeof problemsOf>>({});
    const [busy, setBusy] = useState(false);
    const summary = useRef<HTMLHeadingElement>(null);

    // An answer came: the form shows what was applied.
    if (applied !== answer) {
        setApplied(answer);
        setForm(formOf(answer?.asked ?? null));
        setAnswers(answers + 1);
    }

    function search(next: SearchForm, then?: () => void) {
        const wrongs = problemsOf(next);
        setForm(next);
        setProblems(wrongs);
        if (Object.keys(wrongs).length > 0) return;
        router.post('/search', toSend(next, answer), {
            preserveState: true,
            preserveScroll: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            ...(then ? { onSuccess: then } : {}),
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        search(form);
    }

    const found = <FoundFactsList title={factsTitle(props.facts, answer?.asked)} facts={props.facts?.facts ?? []} />;
    // One that may be what was asked for comes first; a day that was asked for has its answer there too.
    const above = props.facts?.sure || answer?.total === 0 || Boolean(answer?.asked.true_on);

    const toResults = () => {
        summary.current?.focus();
        summary.current?.scrollIntoView({ block: 'center' });
    };

    return (
        <CompanyLayout>
            <Head title="Search" />
            <header>
                <h1 className="text-2xl font-semibold tracking-tight">Search</h1>
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">Find Documents by their details or the words in their files, and what they say of your Contacts and {many}.</p>
            </header>

            <search className="mt-8 block"><form onSubmit={submit} noValidate aria-busy={busy} className="grid items-start gap-6 lg:grid-cols-[16rem_minmax(0,1fr)]">
                <div className="min-w-0 lg:col-span-2">
                    <div className="flex gap-2">
                        <Label htmlFor="search-text" className="sr-only">Words to search for</Label>
                        <SearchBox id="search-text" describedBy="search-tip" value={form.text} onChange={(text) => setForm({ ...form, text })} />
                        <Button type="submit" className="h-11 px-5">Search</Button>
                    </div>
                    <p id="search-tip" className="mt-2 text-xs text-muted-foreground">
                        A Document must have every word. A TIN or invoice number is found with or without its dashes, and “words in quotes” only side by side.
                    </p>
                    {props.history && (
                        <div className="mt-4 flex items-start gap-2.5">
                            <input id="search-history" type="checkbox" checked={form.history === 'yes'} aria-describedby="search-history-hint" className="mt-0.5 size-4 shrink-0 accent-primary"
                                onChange={(event) => {
                                    const next = { ...form, history: event.target.checked ? 'yes' : '' };
                                    if (answer) search(next);
                                    else setForm(next);
                                }} />
                            <div className="min-w-0">
                                <Label htmlFor="search-history" className="leading-5">Include older Versions</Label>
                                <p id="search-history-hint" className="mt-0.5 text-xs text-muted-foreground">Superseded or withdrawn ones, in the Folders you contribute to.</p>
                            </div>
                        </div>
                    )}
                </div>

                <Filters {...props} round={answers} form={form} problems={problems} onChange={setForm} onChoose={search} onClear={() => search(withoutFilters(form), toResults)} />
                {answer ? (
                    <div className="grid min-w-0 gap-6">
                        {above && found}
                        <Results answer={answer} perPage={props.per_page} summary={summary} leftOut={props.history && !answer.asked.history}
                            onSort={(sort) => search({ ...formOf(answer.asked), sort })}
                            onPage={(page) => search({ ...formOf(answer.asked), page: String(page) }, toResults)}
                            onMeant={(text) => search({ ...formOf(answer.asked), text }, toResults)}
                            onAsTyped={() => search({ ...formOf(answer.asked), type: '' }, toResults)} />
                        {!above && found}
                    </div>
                ) : <Start />}
            </form></search>
        </CompanyLayout>
    );
}

function Start() {
    const { one } = useProjectWord();
    return (
        <section aria-labelledby="start-title" className="min-w-0 rounded-lg border bg-card p-5 sm:p-6">
            <h2 id="start-title" className="text-base font-semibold">What you can search for</h2>
            <ul className="mt-3 grid max-w-prose list-disc gap-1.5 pl-5 text-sm text-muted-foreground marker:text-border">
                <li>A word from the title, or any other detail: a reference, an amount, who keeps the paper.</li>
                <li>Words in the file itself, also in a scan or a photo once it was read, a few minutes after it arrives.</li>
                <li>A Document type by a short name for it, such as OR or 2307.</li>
                <li>A question about one Contact or {one}, such as “when does the lease of Santos Bakery end”, in English or Filipino. It is answered from the Facts recorded of it.</li>
            </ul>
            <p className="mt-4 max-w-prose text-sm text-muted-foreground">Results show only what you can open.</p>
        </section>
    );
}

function optionsOf(choices: Choice[]) {
    return choices.map((choice) => ({ value: choice.id, label: choiceLabel(choice) }));
}

function Choose({ id, label, any, value, options, onChange }: { id: string; label: string; any: string; value: string; options: readonly { value: string; label: string }[]; onChange: (value: string) => void }) {
    return (
        <Field id={id} label={label} error={undefined}>
            <Select value={value || ANY} onValueChange={(chosen) => onChange(chosen === ANY ? '' : chosen)}>
                <SelectTrigger id={id} className="w-full min-w-0 bg-card"><SelectValue /></SelectTrigger>
                <SelectContent>
                    <SelectItem value={ANY}>{any}</SelectItem>
                    {options.map((option) => <SelectItem key={option.value} value={option.value}>{option.label}</SelectItem>)}
                </SelectContent>
            </Select>
        </Field>
    );
}

function Filters({ answer, types, folders, contact, project, round, form, problems, onChange, onChoose, onClear }: Props & {
    round: number;
    form: SearchForm;
    problems: ReturnType<typeof problemsOf>;
    onChange: (form: SearchForm) => void;
    /** Search again with this, at once. */
    onChoose: (form: SearchForm) => void;
    onClear: () => void;
}) {
    const used = inUse(formOf(answer?.asked ?? null));
    const [open, setOpen] = useState(false);
    const [more, setMore] = useState(used.further > 0);
    const { one, many } = useProjectWord();
    const id = useId();
    const day = (key: 'dated_from' | 'dated_to', label: string) => (
        <Field id={`${id}-${key}`} label={label} error={undefined}>
            <Input id={`${id}-${key}`} type="date" min="1900-01-01" max="2100-12-31" className="bg-card" value={form[key]} onChange={(event) => onChange({ ...form, [key]: event.target.value })} />
        </Field>
    );
    const amount = (key: 'amount_from' | 'amount_to', label: string) => (
        <Field id={`${id}-${key}`} label={label} error={problems[key]}>
            <Input id={`${id}-${key}`} inputMode="decimal" placeholder="0.00" autoComplete="off" className="bg-card tabular-nums" value={form[key]} {...wrong(`${id}-${key}`, problems[key])}
                onChange={(event) => onChange({ ...form, [key]: event.target.value })} />
        </Field>
    );

    return (
        <section aria-label="Filters" className="min-w-0">
            <Button type="button" variant="outline" className="w-full lg:hidden" aria-expanded={open} aria-controls={`${id}-filters`} onClick={() => setOpen(!open)}>
                <SlidersHorizontal aria-hidden /> {used.all > 0 ? `Filters (${used.all} in use)` : 'Filters'}
            </Button>
            <div id={`${id}-filters`} className={`${open ? 'mt-4 grid' : 'hidden'} gap-4 lg:mt-0 lg:grid`}>
                <Choose id={`${id}-type`} label="Document type" any="Every type" value={form.type} options={optionsOf(answer?.types ?? types)} onChange={(type) => onChoose({ ...form, type })} />
                <Choose id={`${id}-folder`} label="Folder" any="Every Folder" value={form.folder} options={optionsOf(answer?.folders ?? folders)} onChange={(folder) => onChoose({ ...form, folder })} />
                <Choose id={`${id}-status`} label="Status" any="Any status" value={form.status} options={STATUSES} onChange={(status) => onChoose({ ...form, status })} />
                <div className="grid grid-cols-2 gap-3 lg:grid-cols-1 lg:gap-4">
                    {day('dated_from', 'Dated from')}
                    {day('dated_to', 'Dated to')}
                </div>
                <Button type="button" variant="ghost" size="sm" className="-ml-3 justify-self-start" aria-expanded={more} aria-controls={`${id}-more`} onClick={() => setMore(!more)}>{more ? 'Fewer filters' : 'More filters'}</Button>
                <div id={`${id}-more`} hidden={!more} className="grid gap-4 [&[hidden]]:hidden">
                    <Field id={`${id}-contact`} label="Contact" error={undefined}>
                        <ContactPicker key={round} id={`${id}-contact`} contact={form.contact} name={contact ?? ''} error={undefined} onChange={(chosen) => onChange({ ...form, contact: chosen })} />
                    </Field>
                    <Field id={`${id}-project`} label={one} error={undefined}>
                        <RecordPicker<FoundProject> key={round} id={`${id}-project`} chosen={form.project} name={project ?? ''} error={undefined} from="/projects/find" offer={projectChoices} onChange={(chosen) => onChange({ ...form, project: chosen })}
                            none={`Nothing in ${many} has this in its name or code.`} failed={`${many} could not be looked up. Check your connection and type again.`} />
                    </Field>
                    <div className="grid grid-cols-2 gap-3 lg:grid-cols-1 lg:gap-4">
                        {amount('amount_from', 'Amount from')}
                        {amount('amount_to', 'Amount to')}
                    </div>
                    <Choose id={`${id}-currency`} label="Currency" any="Default (PHP)" value={form.currency} options={CURRENCIES.map((each) => ({ value: each, label: each }))} onChange={(currency) => onChange({ ...form, currency })} />
                    <Field id={`${id}-true-on`} label="Facts true on" error={undefined} hint="Today, unless you choose a day.">
                        <Input id={`${id}-true-on`} type="date" min="1900-01-01" max="2100-12-31" className="bg-card" value={form.true_on} {...wrong(`${id}-true-on`, undefined, true)} onChange={(event) => onChange({ ...form, true_on: event.target.value })} />
                    </Field>
                </div>
                <div className="flex flex-wrap gap-2">
                    <Button type="submit" variant="outline">Apply filters</Button>
                    {used.all > 0 && <Button type="button" variant="ghost" onClick={onClear}>Clear filters</Button>}
                </div>
            </div>
        </section>
    );
}

/** Facts that may answer it. Nothing says that one could not be shown. */
function FoundFactsList({ title, facts }: { title: string | null; facts: Fact[] }) {
    if (!title) return null;
    return (
        <section aria-labelledby="facts-title" className="min-w-0 rounded-lg border bg-card">
            <h2 id="facts-title" className="px-5 py-3 text-base font-semibold sm:px-6">{title}</h2>
            {facts.length === 0
                ? <p className="border-t px-5 py-4 text-sm text-muted-foreground sm:px-6">No Fact of that day answers this. Try another day, or fewer words.</p>
                : (
                    <ul className="divide-y border-t">
                        {facts.map((fact) => (
                            <li key={fact.id} className="grid gap-x-6 gap-y-2 px-5 py-4 sm:grid-cols-[minmax(0,14rem)_minmax(0,1fr)] sm:px-6">
                                <div className="min-w-0 text-sm">
                                    <h3 className="break-words">{fact.name}</h3>
                                    <Link href={factsUrl(fact.about)} className="rounded-sm break-words text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{fact.about.name}</Link>
                                </div>
                                <FactSaid fact={fact} main />
                            </li>
                        ))}
                    </ul>
                )}
        </section>
    );
}

function Results({ answer, perPage, summary, leftOut, onSort, onPage, onMeant, onAsTyped }: { answer: Answer; perPage: number; summary: RefObject<HTMLHeadingElement | null>; leftOut: boolean; onSort: (sort: string) => void; onPage: (page: number) => void; onMeant: (text: string) => void; onAsTyped: () => void }) {
    const { asked, documents, read_as: read, total } = answer;
    return (
        <section aria-labelledby="results-title" className="min-w-0 rounded-lg border bg-card">
            <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3 px-5 py-3 sm:px-6">
                <div aria-live="polite">
                    <h2 id="results-title" ref={summary} tabIndex={-1} className="rounded-sm text-base font-semibold tabular-nums outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50">{resultLine(total)}</h2>
                </div>
                {total > 1 && (
                    <div className="flex items-center gap-2">
                        <Label htmlFor="search-sort" className="shrink-0 text-muted-foreground">Sort by</Label>
                        <Select value={asked.sort ?? 'best'} onValueChange={onSort}>
                            <SelectTrigger id="search-sort" size="sm" className="w-40"><SelectValue /></SelectTrigger>
                            <SelectContent>{SORTS.map((sort) => <SelectItem key={sort.value} value={sort.value}>{sort.label}</SelectItem>)}</SelectContent>
                        </Select>
                    </div>
                )}
            </div>
            {read && (
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1 border-t bg-muted/50 px-5 py-2.5 text-sm sm:px-6">
                    <p className="min-w-0 break-words">“{read.text}” was read as the Document type <span className="font-medium">{read.type_name}</span>.</p>
                    <Button type="button" variant="link" size="sm" className="h-auto p-0" onClick={onAsTyped}>Search for the word instead</Button>
                </div>
            )}
            {answer.also.length > 0 && (
                <p className="border-t bg-muted/50 px-5 py-2.5 text-sm break-words sm:px-6">{alsoLine(answer.also)} <span className="text-muted-foreground">Put a word in quotes to find only itself.</span></p>
            )}
            {total === 0 ? (
                <div className="border-t p-5 sm:p-6">
                    <h3 className="text-base font-semibold">No Document matches</h3>
                    {answer.meant && (
                        <p className="mt-1 text-sm">Did you mean <Button type="button" variant="link" className="h-auto p-0 whitespace-normal" onClick={() => onMeant(answer.meant ?? '')}>{answer.meant}</Button>?</p>
                    )}
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        Try fewer words, only the beginning of a word, or fewer filters. The words of a new file can be found a few minutes after it arrives.
                        {leftOut && ' Older Versions are not looked in unless you include them.'}
                    </p>
                </div>
            ) : (
                <ul aria-labelledby="results-title" className="divide-y border-t">
                    {documents.map((document) => <Row key={document.id} document={document} />)}
                </ul>
            )}
            <ListPages page={asked.page ?? 1} perPage={perPage} shown={documents.length} total={total} onPage={onPage} />
        </section>
    );
}

function Row({ document }: { document: Result }) {
    const { label, draft } = standing(document);
    return (
        <li className="px-5 py-4 text-sm sm:px-6">
            <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-1.5">
                <Link href={`/documents/${document.id}`} className="min-w-0 rounded-sm text-[0.9375rem] font-medium break-words text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{document.title}</Link>
                <span className="flex flex-wrap items-center gap-x-3 gap-y-1">
                    {document.expired && <StatusLabel tone="warn">Expired</StatusLabel>}
                    <StatusLabel tone={document.official ? 'ok' : 'neutral'}>{label}</StatusLabel>
                    {draft && <span className="text-xs text-muted-foreground">{draft}</span>}
                </span>
            </div>
            <p className="mt-0.5 break-words text-muted-foreground tabular-nums">{detailsLine(document)}</p>
            {document.snippet && <Words snippet={document.snippet} />}
        </li>
    );
}

/** What the page says around the words. The parts are text, never markup. */
function Words({ snippet }: { snippet: Snippet }) {
    return (
        <p className="mt-2 max-w-prose rounded-md bg-muted/60 px-3 py-2 leading-relaxed break-words">
            <span className="mr-2 text-xs font-medium text-muted-foreground tabular-nums">{placeOf(snippet)}</span>
            {snippet.more_before && '… '}
            {snippet.parts.map((part, at) => (part.found
                // The parts of one snippet never change places.
                ? <mark key={at} className="rounded-sm bg-warn-soft font-semibold text-foreground">{part.text}</mark>
                : <span key={at}>{part.text}</span>))}
            {snippet.more_after && ' …'}
        </p>
    );
}
