// The Document types page (W2.3, D-153): company admins only. Every type of
// the company, the 22 presets and its own, listed beside the chosen one;
// retired types are folded away below the list. A type opens in place for
// its name, aliases, default file-as and fields. A type or field that
// Documents use is retired, never deleted; a preset is never deleted. No
// password re-entry: a type changes nobody's access.
import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { ArrowDown, ArrowUp, CircleCheck, FileText, Plus } from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Textarea } from '@/components/ui/textarea';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import CompanyLayout from '@/layouts/CompanyLayout';
import { KINDS, kindLabel, moved, splitAliases, splitOptions } from '@/lib/document-types';
import type { DocumentType, TypeField } from '@/types';

type Props = { document_types: DocumentType[]; selected: string | null };

function fieldsLine(type: DocumentType) {
    const count = type.fields.filter((field) => !field.retired).length;
    if (count === 0) return 'Filing asks only for the standard details.';
    return count === 1 ? 'Filing asks for 1 field of its own, all optional.' : `Filing asks for ${count} fields of its own, all optional.`;
}

export default function Index({ document_types, selected }: Props) {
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
                {current && <TypeDetail key={current.id} type={current} />}
            </div>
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

function Pill({ tone = 'neutral', children }: { tone?: 'neutral' | 'warn'; children: ReactNode }) {
    const colours = tone === 'warn' ? 'bg-warn-soft text-warn' : 'bg-muted';
    return <span className={`inline-flex items-center rounded-full px-2 py-0.5 text-xs font-medium ${colours}`}>{children}</span>;
}

type TypeMode = 'edit' | 'retire' | 'delete' | 'field' | null;

function TypeDetail({ type }: { type: DocumentType }) {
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
                        : `Filed as ${type.default_file_as === 'draft' ? 'a Draft' : 'Official'} unless the person filing chooses otherwise. ${fieldsLine(type)}`}
                </p>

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
    });
    const input = useRef<HTMLInputElement>(null);

    useEffect(() => {
        input.current?.focus();
        input.current?.select();
    }, []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({ ...data, aliases: splitAliases(data.aliases) }));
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
            <div className="flex gap-2">
                <Button type="submit" disabled={form.processing || form.data.name.trim() === ''}>{form.processing ? busyLabel : submitLabel}</Button>
                <Button type="button" variant="ghost" onClick={onDone}>Cancel</Button>
            </div>
        </form>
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
