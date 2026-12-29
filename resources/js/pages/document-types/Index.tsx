// The Document types page (W2.3, D-153): company admins only. Every type of
// the company, the 22 presets and its own, listed beside the chosen one;
// retired types are folded away below the list. A type opens in place for
// its name, aliases, default file-as and fields. A type or field that
// Documents use is retired, never deleted; a preset is never deleted. No
// password re-entry: a type changes nobody's access. Below, the Folder each
// sensitivity label suggests (W2.6, D-157); each type has the Folder it
// starts with when a file is attached to a Contact or Project (W6.4, D-180).
import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { ArrowDown, ArrowUp, CircleCheck, FileText, Plus } from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { useProjectWord } from '@/components/project-parts';
import { ApprovalSteps } from '@/components/approval-steps';
import { TypeRetention } from '@/components/type-retention';
import { TypeTabs } from '@/components/type-tabs';
import { UsualFacts } from '@/components/usual-facts';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Textarea } from '@/components/ui/textarea';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import CompanyLayout from '@/layouts/CompanyLayout';
import { type ApprovalStep, type Approvers, KINDS, kindLabel, moved, reminderLine, splitAliases, splitOptions } from '@/lib/document-types';
import type { ListedFact } from '@/lib/facts';
import type { Rule } from '@/lib/retention';
import { COMMON_STATUSES, SENSITIVITIES, sensitivityLabel } from '@/lib/sensitivity';
import type { DocumentType, Sensitivity, Suggestion, SuggestionChoice, TypeField } from '@/types';

type Props = {
    document_types: DocumentType[];
    selected: string | null;
    folders: SuggestionChoice[];
    suggestions: Suggestion[];
    /** By type, only for one that has it: null is a Folder this admin may not know. */
    default_folders: Record<string, string | null>;
    /** By type, only for one that has any (W14.13). */
    usual_facts: Record<string, ListedFact[]>;
    /** How long the Documents of each are kept; not there for one without a rule (W11.1). */
    retention: Record<string, Rule>;
    /** Who approves the Versions of each type that needs it. */
    steps: Record<string, ApprovalStep[]>;
    approvers: Approvers;
};

/** "Nothing chosen" in a select, which cannot be blank there. */
const NONE = 'none';

function fieldsLine(type: DocumentType) {
    const count = type.fields.filter((field) => !field.retired).length;
    if (count === 0) return 'Filing asks only for the standard details.';
    return count === 1 ? 'Filing asks for 1 field of its own, all optional.' : `Filing asks for ${count} fields of its own, all optional.`;
}

export default function Index({ document_types, selected, folders, suggestions, default_folders: defaults, usual_facts: usual, steps, approvers, retention }: Props) {
    const flash = usePage().flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;
    const offered = document_types.filter((type) => !type.retired);
    const retired = document_types.filter((type) => type.retired);
    const current = document_types.find((type) => type.id === selected) ?? offered[0] ?? document_types[0] ?? null;
    const [creating, setCreating] = useState(false);

    return (
        <CompanyLayout>
            <Head title="Document types" />

            <div className="flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">Document types</h1>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        What your company files, and the details filing asks for with each. Retire a type you no longer use: Documents keep it.
                    </p>
                </div>
                {!creating && (
                    <Button onClick={() => setCreating(true)} aria-expanded={false} aria-controls="new-type">
                        <Plus aria-hidden /> New type
                    </Button>
                )}
            </div>

            <TypeTabs current="/document-types" />
            <output aria-live="polite" className="block">
                {status && (
                    <p className="mt-6 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok">
                        <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden />
                        {status}
                    </p>
                )}
            </output>

            {creating && (
                <InPlace id="new-type" title="New Document type" hint="It is offered when filing at once. Add its fields after it is created.">
                    <TypeForm url="/document-types" submitLabel="Create type" busyLabel="Creating…" onDone={() => setCreating(false)} />
                </InPlace>
            )}

            <div className="mt-8 grid items-start gap-6 lg:grid-cols-[17rem_minmax(0,1fr)]">
                <div className="flex min-w-0 flex-col gap-3">
                    <TypeList types={offered} label="Document types" selected={current?.id ?? null} />
                    {retired.length > 0 && (
                        <details className="rounded-lg border bg-card" open={current?.retired}>
                            <summary className="cursor-pointer px-4 py-2.5 text-sm font-medium text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring">
                                Retired ({retired.length})
                            </summary>
                            <TypeList types={retired} label="Retired Document types" selected={current?.id ?? null} inside />
                        </details>
                    )}
                </div>
                {current && <TypeDetail key={current.id} type={current} folders={folders} folder={defaults[current.id]} usual={usual[current.id] ?? []} steps={steps[current.id] ?? []} approvers={approvers} retention={retention[current.id] ?? null} />}
            </div>

            <SuggestedFolders folders={folders} suggestions={suggestions} />
        </CompanyLayout>
    );
}

function TypeList({ types, label, selected, inside = false }: { types: DocumentType[]; label: string; selected: string | null; inside?: boolean }) {
    return (
        <nav aria-label={label} className={inside ? 'border-t py-2' : 'rounded-lg border bg-card py-2'}>
            <ul>
                {types.map((type) => {
                    const isCurrent = type.id === selected;
                    const fields = type.fields.filter((field) => !field.retired).length;
                    return (
                        <li key={type.id}>
                            <Link
                                href={`/document-types?type=${type.id}`}
                                preserveScroll
                                aria-current={isCurrent ? 'page' : undefined}
                                className={`flex items-center gap-2 px-4 py-2 text-sm transition-colors hover:bg-muted/60 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring ${isCurrent ? 'bg-muted font-medium' : ''}`}
                            >
                                <FileText className={`size-4 shrink-0 ${isCurrent ? 'text-primary' : 'text-muted-foreground'}`} aria-hidden />
                                <span className="min-w-0 flex-1 truncate" title={type.name}>{type.name}</span>
                                <span className="text-xs text-muted-foreground tabular-nums">
                                    {fields}
                                    <span className="sr-only"> {fields === 1 ? 'field' : 'fields'}</span>
                                </span>
                            </Link>
                        </li>
                    );
                })}
            </ul>
        </nav>
    );
}

/** The Folder filing starts with for each label. Each choice is saved at once. */
function SuggestedFolders({ folders, suggestions }: { folders: SuggestionChoice[]; suggestions: Suggestion[] }) {
    return (
        <section aria-labelledby="suggested-title" className="mt-10">
            <h2 id="suggested-title" className="text-base font-semibold">Suggested Folders</h2>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                The Folder filing starts with for each sensitivity label. It is suggested only to people who can file there, and they can choose another.
            </p>
            <ul className="mt-4 divide-y rounded-lg border bg-card">
                {suggestions.map((suggestion) => <SuggestedFolder key={suggestion.sensitivity} suggestion={suggestion} folders={folders} />)}
            </ul>
        </section>
    );
}

/** The value of a Folder this admin may not see; it can be replaced, not chosen. */
const HIDDEN = 'hidden';

function SuggestedFolder({ suggestion, folders }: { suggestion: Suggestion; folders: SuggestionChoice[] }) {
    const id = `suggested-${suggestion.sensitivity}`;
    return (
        <li className="grid gap-2 px-4 py-3 sm:grid-cols-[15rem_minmax(0,1fr)] sm:items-center">
            <Label htmlFor={id}>{sensitivityLabel(suggestion.sensitivity)}</Label>
            <FolderChoice id={id} folder={suggestion.folder} hidden={suggestion.hidden} none="No suggestion" folders={folders} url="/suggested-folders" more={{ sensitivity: suggestion.sensitivity }} />
        </li>
    );
}

/** One Folder or none, saved as soon as it is chosen. */
function FolderChoice({ id, folder, hidden, none, folders, url, more = {} }: { id: string; folder: string | null; hidden: boolean; none: string; folders: SuggestionChoice[]; url: string; more?: Record<string, string> }) {
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string | undefined>();

    function choose(value: string) {
        setBusy(true);
        setProblem(undefined);
        router.post(url, { ...more, folder: value === NONE ? '' : value }, {
            preserveScroll: true,
            preserveState: true,
            onError: (errors) => setProblem(errors.folder ?? Object.values(errors)[0]),
            onFinish: () => setBusy(false),
        });
    }

    return (
        <div className="grid min-w-0 gap-1.5">
            <Select value={hidden ? HIDDEN : (folder ?? NONE)} disabled={busy} onValueChange={choose}>
                <SelectTrigger id={id} className="w-full min-w-0 sm:max-w-md" aria-invalid={problem ? true : undefined}><SelectValue /></SelectTrigger>
                <SelectContent>
                    <SelectItem value={NONE}>{none}</SelectItem>
                    {hidden && <SelectItem value={HIDDEN} disabled>A Folder you can’t see</SelectItem>}
                    {folders.map((one) => (
                        <SelectItem key={one.id} value={one.id}>{one.path}{one.closed && ' (Confidential, you can’t open it)'}</SelectItem>
                    ))}
                </SelectContent>
            </Select>
            <FieldError message={problem} />
        </div>
    );
}

/** What a type sets beside its fields, one line each, and only what is set (W2.6). */
function settingsLines(type: DocumentType) {
    return [
        type.default_sensitivity && `Labelled ${sensitivityLabel(type.default_sensitivity)} unless the person filing chooses otherwise.`,
        type.issue_statuses.length > 0 && `Issue statuses: ${type.issue_statuses.join(', ')}.`,
        type.usually_on_paper && 'Usually kept on paper.',
        type.usually_expires && 'Usually has an expiry date.',
        reminderLine(type.remind_days),
    ].filter((line) => typeof line === 'string');
}

function Pill({ tone = 'neutral', children }: { tone?: 'neutral' | 'warn'; children: ReactNode }) {
    const colours = tone === 'warn' ? 'bg-warn-soft text-warn' : 'bg-muted';
    return <span className={`inline-flex items-center rounded-full px-2 py-0.5 text-xs font-medium ${colours}`}>{children}</span>;
}

type TypeMode = 'edit' | 'retire' | 'delete' | 'field' | null;

function TypeDetail({ type, folders, folder, usual, steps, approvers, retention }: { type: DocumentType; folders: SuggestionChoice[]; /** Its default Folder: not there for none, null for a hidden one. */ folder: string | null | undefined; usual: ListedFact[]; steps: ApprovalStep[]; approvers: Approvers; retention: Rule | null }) {
    const { one } = useProjectWord();
    const [mode, setMode] = useState<TypeMode>(null);
    const toggle = (next: TypeMode) => setMode((now) => (now === next ? null : next));
    const order = type.fields.map((field) => field.id);

    return (
        <section aria-labelledby="type-title" className="min-w-0 rounded-lg border bg-card">
            <div className="p-5 sm:p-6">
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                    <h2 id="type-title" className="text-lg font-semibold break-words">{type.name}</h2>
                    {type.preset_key && <Pill>Preset</Pill>}
                    {type.retired && <Pill tone="warn">Retired</Pill>}
                </div>
                <p className="mt-0.5 text-sm text-muted-foreground">
                    {type.aliases.length > 0 ? `Also found as ${type.aliases.join(', ')}` : 'No aliases'}
                </p>
                <p className="mt-3 max-w-prose text-sm">
                    {type.retired
                        ? 'Not offered when filing. Documents that have it keep it.'
                        : type.needs_approval ? `Filed as a Draft, which needs approval before it is Official. ${fieldsLine(type)}`
                        : `Filed as ${type.default_file_as === 'draft' ? 'a Draft' : 'Official'} unless the person filing chooses otherwise. ${fieldsLine(type)}`}
                </p>
                {!type.retired && settingsLines(type).length > 0 && (
                    <ul className="mt-2 grid max-w-prose gap-1 text-sm">
                        {settingsLines(type).map((line) => <li key={line} className="break-words">{line}</li>)}
                    </ul>
                )}

                <div className="mt-5 flex flex-wrap gap-2">
                    <Button variant="outline" size="sm" aria-expanded={mode === 'edit'} onClick={() => toggle('edit')}>Edit</Button>
                    <Button variant="outline" size="sm" aria-expanded={mode === 'retire'} onClick={() => toggle('retire')}>{type.retired ? 'Restore' : 'Retire'}</Button>
                    {!type.preset_key && (
                        <Button variant="ghost" size="sm" aria-expanded={mode === 'delete'} onClick={() => toggle('delete')}>Delete</Button>
                    )}
                </div>

                {mode === 'edit' && (
                    <InPlace title={`Edit ${type.name}`}>
                        <TypeForm url={`/document-types/${type.id}`} initial={type} submitLabel="Save" busyLabel="Saving…" onDone={() => setMode(null)} />
                    </InPlace>
                )}
                {mode === 'retire' && (
                    <Confirm
                        question={type.retired ? `Restore ${type.name}?` : `Retire ${type.name}?`}
                        explanation={type.retired
                            ? 'It is offered when filing again.'
                            : 'It is no longer offered when filing. Documents that have it keep it, and you can restore it at any time.'}
                        action={type.retired ? 'Restore type' : 'Retire type'}
                        busyAction={type.retired ? 'Restoring…' : 'Retiring…'}
                        send={(options) => router.post(`/document-types/${type.id}/retired`, { retired: type.retired ? 'no' : 'yes' }, options)}
                        errorKey="retired"
                        onDone={() => setMode(null)}
                    />
                )}
                {mode === 'delete' && (
                    <Confirm
                        question={`Delete ${type.name}?`}
                        explanation="Only a type that no Document has can be deleted, and its fields go with it. This cannot be undone."
                        action="Delete type"
                        busyAction="Deleting…"
                        send={(options) => router.delete(`/document-types/${type.id}`, options)}
                        errorKey="document_type"
                        onDone={() => setMode(null)}
                    />
                )}
            </div>

            <section aria-labelledby="folder-title" className="border-t p-5 sm:p-6">
                <h3 id="folder-title" className="text-base font-semibold"><label htmlFor="default-folder">Default Folder</label></h3>
                <p className="mt-1 mb-3 max-w-prose text-sm text-muted-foreground">
                    Where a file of this type goes when it is attached on a Contact’s or {one}’s page. It is offered only to people who can file there, and they can choose another.
                </p>
                <FolderChoice id="default-folder" folder={folder ?? null} hidden={folder === null} none="None" folders={folders} url={`/document-types/${type.id}/folder`} />
            </section>

            <section aria-labelledby="fields-title" className="border-t p-5 sm:p-6">
                <div className="flex flex-wrap items-center justify-between gap-3">
                    <div>
                        <h3 id="fields-title" className="text-base font-semibold">Fields</h3>
                        <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                            Asked for when filing, after the standard details, and all optional. A field’s kind never changes.
                        </p>
                    </div>
                    {mode !== 'field' && (
                        <Button variant="outline" size="sm" aria-expanded={false} onClick={() => setMode('field')}>
                            <Plus aria-hidden /> Add field
                        </Button>
                    )}
                </div>

                {mode === 'field' && (
                    <InPlace title={`New field for ${type.name}`}>
                        <NewFieldForm type={type} onDone={() => setMode(null)} />
                    </InPlace>
                )}

                {type.fields.length === 0 ? (
                    <p className="mt-4 rounded-md border border-dashed px-4 py-3 text-sm text-muted-foreground">
                        No fields yet, so filing asks only for the standard details.
                    </p>
                ) : (
                    <ol className="mt-4 divide-y rounded-lg border">
                        {type.fields.map((field, index) => (
                            <FieldRow key={field.id} type={type} field={field} index={index} order={order} />
                        ))}
                    </ol>
                )}
            </section>

            <ApprovalSteps type={type} steps={steps} approvers={approvers} />
            <TypeRetention type={type} rule={retention} />
            <UsualFacts type={type} facts={usual} />
        </section>
    );
}

/** A form that opens in place, above what it changes. */
function InPlace({ id, title, hint, children }: { id?: string; title: string; hint?: string; children: ReactNode }) {
    return (
        <section id={id} aria-label={title} className="mt-5 rounded-lg border bg-card p-5">
            <h3 className="text-base font-semibold">{title}</h3>
            {hint && <p className="mt-1 max-w-prose text-sm text-muted-foreground">{hint}</p>}
            <div className="mt-4">{children}</div>
        </section>
    );
}

type VisitOptions = { preserveScroll: true; onSuccess: () => void; onError: (errors: Record<string, string>) => void; onFinish: () => void };

/** A confirmation in place, with the server's reason when it refuses. */
function Confirm({ question, explanation, action, busyAction, send, errorKey, onDone }: {
    question: string;
    explanation: string;
    action: string;
    busyAction: string;
    send: (options: VisitOptions) => void;
    errorKey: string;
    onDone: () => void;
}) {
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const confirm = useRef<HTMLButtonElement>(null);

    useEffect(() => confirm.current?.focus(), []);

    function go() {
        setBusy(true);
        setProblem(null);
        send({
            preserveScroll: true,
            onSuccess: onDone,
            onError: (errors) => setProblem(errors[errorKey] ?? Object.values(errors)[0] ?? null),
            onFinish: () => setBusy(false),
        });
    }

    return (
        <fieldset className="mt-5 grid gap-3 rounded-lg border bg-card p-5">
            <legend className="sr-only">{question}</legend>
            <p className="text-sm font-medium">{question}</p>
            <p className="max-w-prose text-sm text-muted-foreground">{explanation}</p>
            <FieldError message={problem ?? undefined} />
            <div className="flex gap-2">
                <Button ref={confirm} variant="outline" size="sm" disabled={busy} onClick={go}>{busy ? busyAction : action}</Button>
                <Button variant="ghost" size="sm" disabled={busy} onClick={onDone}>Cancel</Button>
            </div>
        </fieldset>
    );
}

function TypeForm({ url, initial, submitLabel, busyLabel, onDone }: { url: string; initial?: DocumentType; submitLabel: string; busyLabel: string; onDone: () => void }) {
    const form = useForm({
        name: initial?.name ?? '',
        aliases: initial?.aliases.join(', ') ?? '',
        default_file_as: (initial?.default_file_as ?? 'official') as string,
        default_sensitivity: (initial?.default_sensitivity ?? '') as Sensitivity | '',
        issue_statuses: initial?.issue_statuses.join('\n') ?? '',
        usually_on_paper: initial?.usually_on_paper ?? false,
        usually_expires: initial?.usually_expires ?? false,
        remind_days: (initial?.remind_days ?? [30]).join(', '),
    });
    const input = useRef<HTMLInputElement>(null);

    useEffect(() => {
        input.current?.focus();
        input.current?.select();
    }, []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({ ...data, aliases: splitAliases(data.aliases), remind_days: splitAliases(data.remind_days), issue_statuses: splitOptions(data.issue_statuses) }));
        form.post(url, { preserveScroll: true, onSuccess: onDone });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <div className="grid gap-1.5">
                <Label htmlFor="type-name">Name</Label>
                <Input id="type-name" ref={input} autoComplete="off" maxLength={100} value={form.data.name}
                    aria-invalid={form.errors.name ? true : undefined}
                    onChange={(e) => form.setData('name', e.target.value)} />
                <FieldError message={form.errors.name} />
            </div>
            <div className="grid gap-1.5">
                <Label htmlFor="type-aliases">Aliases</Label>
                <Input id="type-aliases" autoComplete="off" value={form.data.aliases}
                    aria-invalid={form.errors.aliases ? true : undefined}
                    aria-describedby={form.errors.aliases ? undefined : 'type-aliases-hint'}
                    onChange={(e) => form.setData('aliases', e.target.value)} />
                {form.errors.aliases
                    ? <FieldError message={form.errors.aliases} />
                    : <p id="type-aliases-hint" className="text-xs text-muted-foreground">Other names people use for it, separated by commas, such as OR, Official Receipt. Up to 10.</p>}
            </div>
            <div className="grid gap-1.5">
                <Label id="type-file-as">Filed as</Label>
                <ToggleGroup type="single" variant="outline" aria-labelledby="type-file-as" value={form.data.default_file_as}
                    onValueChange={(value) => value && form.setData('default_file_as', value)}>
                    <ToggleGroupItem value="official" className="px-4">Official</ToggleGroupItem>
                    <ToggleGroupItem value="draft" className="px-4">Draft</ToggleGroupItem>
                </ToggleGroup>
                <p className="text-xs text-muted-foreground">The choice filing starts with; the person filing can change it.</p>
            </div>
            <div className="grid gap-1.5">
                <Label htmlFor="type-sensitivity">Sensitivity label</Label>
                <Select value={form.data.default_sensitivity || NONE}
                    onValueChange={(value) => form.setData('default_sensitivity', value === NONE ? '' : (value as Sensitivity))}>
                    <SelectTrigger id="type-sensitivity" className="w-full" aria-describedby="type-sensitivity-hint"
                        aria-invalid={form.errors.default_sensitivity ? true : undefined}><SelectValue /></SelectTrigger>
                    <SelectContent>
                        <SelectItem value={NONE}>No label</SelectItem>
                        {SENSITIVITIES.map((s) => <SelectItem key={s.value} value={s.value}>{s.label}</SelectItem>)}
                    </SelectContent>
                </Select>
                {form.errors.default_sensitivity
                    ? <FieldError message={form.errors.default_sensitivity} />
                    : <p id="type-sensitivity-hint" className="text-xs text-muted-foreground">The label filing starts with. It changes nobody’s access, and Documents already filed keep theirs.</p>}
            </div>
            <div className="grid gap-1.5">
                <Label htmlFor="type-statuses">Issue statuses</Label>
                <Textarea id="type-statuses" rows={4} value={form.data.issue_statuses}
                    aria-invalid={form.errors.issue_statuses ? true : undefined}
                    aria-describedby={form.errors.issue_statuses ? undefined : 'type-statuses-hint'}
                    onChange={(e) => form.setData('issue_statuses', e.target.value)} />
                {form.errors.issue_statuses
                    ? <FieldError message={form.errors.issue_statuses} />
                    : <p id="type-statuses-hint" className="text-xs text-muted-foreground">For drawings and plans: what a Version was issued for. One per line, up to 20. Leave it empty and filing does not ask.</p>}
                {form.data.issue_statuses.trim() === '' && (
                    <Button type="button" variant="outline" size="sm" className="justify-self-start"
                        onClick={() => form.setData('issue_statuses', COMMON_STATUSES.join('\n'))}>
                        Use the common ones
                    </Button>
                )}
            </div>
            <fieldset className="grid gap-2">
                <legend className="mb-2 text-sm font-medium">Hints when filing</legend>
                <CheckLine id="type-on-paper" checked={form.data.usually_on_paper} onChange={(on) => form.setData('usually_on_paper', on)}>Usually kept on paper</CheckLine>
                <CheckLine id="type-expires" checked={form.data.usually_expires} onChange={(on) => form.setData('usually_expires', on)}>Usually has an expiry date</CheckLine>
                <p className="text-xs text-muted-foreground">A short hint beside the question. Filing never requires an answer.</p>
            </fieldset>
            <div className="grid gap-1.5">
                <Label htmlFor="type-remind">Remind before the expiry date</Label>
                <Input id="type-remind" autoComplete="off" value={form.data.remind_days}
                    aria-invalid={form.errors.remind_days ? true : undefined}
                    aria-describedby={form.errors.remind_days ? undefined : 'type-remind-hint'}
                    onChange={(e) => form.setData('remind_days', e.target.value)} />
                {form.errors.remind_days
                    ? <FieldError message={form.errors.remind_days} />
                    : <p id="type-remind-hint" className="text-xs text-muted-foreground">How many days before, up to three times, separated by commas, such as 60, 30, 7. Leave it empty for no reminder.</p>}
            </div>
            <div className="flex gap-2">
                <Button type="submit" disabled={form.processing || form.data.name.trim() === ''}>{form.processing ? busyLabel : submitLabel}</Button>
                <Button type="button" variant="ghost" onClick={onDone}>Cancel</Button>
            </div>
        </form>
    );
}

function CheckLine({ id, checked, onChange, children }: { id: string; checked: boolean; onChange: (checked: boolean) => void; children: ReactNode }) {
    return (
        <label htmlFor={id} className="flex items-start gap-2 text-sm">
            <input id={id} type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} className="mt-0.5 size-4 shrink-0 accent-primary" />
            {children}
        </label>
    );
}

function OptionsInput({ id, value, error, onChange }: { id: string; value: string; error?: string | undefined; onChange: (value: string) => void }) {
    return (
        <div className="grid gap-1.5">
            <Label htmlFor={id}>Choices</Label>
            <Textarea id={id} rows={4} value={value}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? undefined : `${id}-hint`}
                onChange={(e) => onChange(e.target.value)} />
            {error
                ? <FieldError message={error} />
                : <p id={`${id}-hint`} className="text-xs text-muted-foreground">One per line, in the order they are offered. Up to 50.</p>}
        </div>
    );
}

function NewFieldForm({ type, onDone }: { type: DocumentType; onDone: () => void }) {
    const form = useForm({ label: '', kind: 'text', options: '' });
    const input = useRef<HTMLInputElement>(null);

    useEffect(() => input.current?.focus(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({ ...data, options: data.kind === 'choice' ? splitOptions(data.options) : [] }));
        form.post(`/document-types/${type.id}/fields`, { preserveScroll: true, onSuccess: onDone });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <div className="grid gap-1.5">
                <Label htmlFor="field-label">Label</Label>
                <Input id="field-label" ref={input} autoComplete="off" maxLength={100} value={form.data.label}
                    aria-invalid={form.errors.label ? true : undefined}
                    onChange={(e) => form.setData('label', e.target.value)} />
                <FieldError message={form.errors.label} />
            </div>
            <div className="grid gap-1.5">
                <Label htmlFor="field-kind">Kind</Label>
                <Select value={form.data.kind} onValueChange={(kind) => form.setData('kind', kind)}>
                    <SelectTrigger id="field-kind" className="w-full" aria-invalid={form.errors.kind ? true : undefined} aria-describedby="field-kind-hint">
                        <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                        {KINDS.map((kind) => <SelectItem key={kind.value} value={kind.value}>{kind.label}</SelectItem>)}
                    </SelectContent>
                </Select>
                {form.errors.kind
                    ? <FieldError message={form.errors.kind} />
                    : <p id="field-kind-hint" className="text-xs text-muted-foreground">It cannot be changed later. An amount comes with its currency, PHP unless chosen.</p>}
            </div>
            {form.data.kind === 'choice' && (
                <OptionsInput id="field-options" value={form.data.options} error={form.errors.options} onChange={(value) => form.setData('options', value)} />
            )}
            <div className="flex gap-2">
                <Button type="submit" disabled={form.processing || form.data.label.trim() === ''}>{form.processing ? 'Adding…' : 'Add field'}</Button>
                <Button type="button" variant="ghost" onClick={onDone}>Cancel</Button>
            </div>
        </form>
    );
}

function EditFieldForm({ type, field, onDone }: { type: DocumentType; field: TypeField; onDone: () => void }) {
    const form = useForm({ label: field.label, options: field.options.join('\n') });
    const input = useRef<HTMLInputElement>(null);
    const id = `field-${field.id}`;

    useEffect(() => {
        input.current?.focus();
        input.current?.select();
    }, []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({ ...data, options: field.kind === 'choice' ? splitOptions(data.options) : [] }));
        form.post(`/document-types/${type.id}/fields/${field.id}`, { preserveScroll: true, onSuccess: onDone });
    }

    return (
        <form onSubmit={submit} noValidate className="mt-3 grid gap-4 sm:max-w-md">
            <div className="grid gap-1.5">
                <Label htmlFor={`${id}-label`}>Label</Label>
                <Input id={`${id}-label`} ref={input} autoComplete="off" maxLength={100} value={form.data.label}
                    aria-invalid={form.errors.label ? true : undefined}
                    onChange={(e) => form.setData('label', e.target.value)} />
                <FieldError message={form.errors.label} />
            </div>
            {field.kind === 'choice' && (
                <OptionsInput id={`${id}-options`} value={form.data.options} error={form.errors.options} onChange={(value) => form.setData('options', value)} />
            )}
            {field.kind === 'choice' && (
                <p className="-mt-2 text-xs text-muted-foreground">A choice you take out is no longer offered; Documents that have it keep it.</p>
            )}
            <div className="flex gap-2">
                <Button type="submit" size="sm" disabled={form.processing || form.data.label.trim() === ''}>{form.processing ? 'Saving…' : 'Save'}</Button>
                <Button type="button" size="sm" variant="ghost" onClick={onDone}>Cancel</Button>
            </div>
        </form>
    );
}

type FieldMode = 'edit' | 'retire' | 'delete' | null;

function FieldRow({ type, field, index, order }: { type: DocumentType; field: TypeField; index: number; order: string[] }) {
    const [mode, setMode] = useState<FieldMode>(null);
    const [moving, setMoving] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const toggle = (next: FieldMode) => setMode((now) => (now === next ? null : next));

    function move(step: -1 | 1) {
        setMoving(true);
        setProblem(null);
        router.post(`/document-types/${type.id}/field-order`, { fields: moved(order, index, step) }, {
            preserveScroll: true,
            onError: (errors) => setProblem(errors.fields ?? null),
            onFinish: () => setMoving(false),
        });
    }

    return (
        <li className="px-4 py-3">
            <div className="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-start">
                <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                        <span className={`text-sm font-medium break-words ${field.retired ? 'text-muted-foreground' : ''}`}>{field.label}</span>
                        {field.retired && <Pill tone="warn">Retired</Pill>}
                    </div>
                    <div className="text-xs break-words text-muted-foreground">
                        {kindLabel(field.kind)}
                        {field.kind === 'choice' && `: ${field.options.join(', ')}`}
                        {field.preset_key && ' · from the preset'}
                    </div>
                </div>
                <div className="flex flex-wrap items-center gap-1.5">
                    <Button variant="ghost" size="icon-sm" disabled={moving || index === 0} onClick={() => move(-1)} aria-label={`Move ${field.label} up`}>
                        <ArrowUp aria-hidden />
                    </Button>
                    <Button variant="ghost" size="icon-sm" disabled={moving || index === order.length - 1} onClick={() => move(1)} aria-label={`Move ${field.label} down`}>
                        <ArrowDown aria-hidden />
                    </Button>
                    <Button variant="outline" size="sm" aria-expanded={mode === 'edit'} onClick={() => toggle('edit')} aria-label={`Edit ${field.label}`}>Edit</Button>
                    <Button variant="outline" size="sm" aria-expanded={mode === 'retire'} onClick={() => toggle('retire')} aria-label={`${field.retired ? 'Restore' : 'Retire'} ${field.label}`}>
                        {field.retired ? 'Restore' : 'Retire'}
                    </Button>
                    {!field.preset_key && (
                        <Button variant="ghost" size="sm" aria-expanded={mode === 'delete'} onClick={() => toggle('delete')} aria-label={`Delete ${field.label}`}>Delete</Button>
                    )}
                </div>
            </div>
            <FieldError message={problem ?? undefined} />

            {mode === 'edit' && <EditFieldForm type={type} field={field} onDone={() => setMode(null)} />}
            {mode === 'retire' && (
                <Confirm
                    question={field.retired ? `Restore ${field.label}?` : `Retire ${field.label}?`}
                    explanation={field.retired
                        ? 'Filing asks for it again.'
                        : 'Filing no longer asks for it. Documents keep the values they have, and you can restore it at any time.'}
                    action={field.retired ? 'Restore field' : 'Retire field'}
                    busyAction={field.retired ? 'Restoring…' : 'Retiring…'}
                    send={(options) => router.post(`/document-types/${type.id}/fields/${field.id}/retired`, { retired: field.retired ? 'no' : 'yes' }, options)}
                    errorKey="retired"
                    onDone={() => setMode(null)}
                />
            )}
            {mode === 'delete' && (
                <Confirm
                    question={`Delete ${field.label}?`}
                    explanation="Only a field that no Document has a value for can be deleted. This cannot be undone."
                    action="Delete field"
                    busyAction="Deleting…"
                    send={(options) => router.delete(`/document-types/${type.id}/fields/${field.id}`, options)}
                    errorKey="field"
                    onDone={() => setMode(null)}
                />
            )}
        </li>
    );
}
