// The pack builder (W13.1, D-238): one form with all that a pack holds. It is
// saved as a draft as often as needed; publishing it, with the password, makes
// a version that never changes. A row that was published keeps its key, so
// that companies which renamed theirs are not given another.
import { Head, Link, router, useForm } from '@inertiajs/react';
import { ArrowLeft, ArrowUp, Plus } from 'lucide-react';
import { type FormEvent, type ReactNode, useRef, useState } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { useReentry } from '@/components/reentry-dialog';
import { StatusLabel } from '@/components/status-label';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Textarea } from '@/components/ui/textarea';
import ConsoleLayout from '@/layouts/ConsoleLayout';
import { KINDS, moved } from '@/lib/document-types';
import { type FactKind, KINDS as FACT_KINDS } from '@/lib/facts';
import { changed, type FactRow, type FieldRow, type FolderRow, newFact, newField, newFolder, newType, nextId, type Pack as Shown, packState, sent, typed, type TypeRow, typeLine } from '@/lib/packs';
import { type CountFrom, countFrom } from '@/lib/retention';
import { SENSITIVITIES } from '@/lib/sensitivity';

/** "Nothing chosen" in a select, which cannot be blank there. */
const NONE = 'none';

type Errors = Partial<Record<string, string>>;

export default function Pack({ pack }: { pack: Shown }) {
    const { tone, label } = packState(pack);
    return (
        <ConsoleLayout>
            <Head title={`${pack.name} · Staff console`} />
            <Link href="/console/packs" className="inline-flex items-center gap-1.5 rounded-sm text-sm text-muted-foreground hover:text-foreground"><ArrowLeft aria-hidden className="size-3.5" />Industry packs</Link>
            <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-1">
                <h1 className="text-2xl font-semibold tracking-tight break-words">{pack.name}</h1>
                <StatusLabel tone={tone}>{label}</StatusLabel>
            </div>
            <FlashStatus />
            {/* What was saved comes back with its keys, in a form of its own. */}
            <Building key={pack.edits} pack={pack} />
        </ConsoleLayout>
    );
}

function Building({ pack }: { pack: Shown }) {
    const [start] = useState(() => typed(pack.draft));
    const form = useForm(start);
    const element = useRef<HTMLFormElement>(null);
    const refused = useFirstWrong(element);
    const { data, setData } = form;
    const errors = form.errors as Errors;

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((now) => ({ ...sent(now), edits: pack.edits }) as unknown as typeof now);
        form.post(`/console/packs/${pack.id}`, { preserveScroll: true, onError: refused });
    }

    return (
        <>
            <form ref={element} onSubmit={submit} noValidate className="mt-6 grid gap-6">
                <Part title="The pack">
                    <Field id="name" label="Name" error={errors.name}>
                        <Input id="name" autoComplete="off" maxLength={80} value={data.name} {...wrong('name', errors.name)} onChange={(e) => setData('name', e.target.value)} />
                    </Field>
                    <Field id="about" label="About" hint="For the admin who chooses: whom it is for and what it adds." error={errors.about}>
                        <Textarea id="about" rows={3} maxLength={1000} value={data.about} {...wrong('about', errors.about, true)} onChange={(e) => setData('about', e.target.value)} />
                    </Field>
                    <div className="grid gap-4 sm:grid-cols-2">
                        <Field id="one" label="Word for a Project" hint="Such as Engagement. Leave both empty for none." error={errors.one}>
                            <Input id="one" autoComplete="off" maxLength={30} value={data.one} {...wrong('one', errors.one, true)} onChange={(e) => setData('one', e.target.value)} />
                        </Field>
                        <Field id="many" label="For more than one" hint="Such as Engagements." error={errors.many}>
                            <Input id="many" autoComplete="off" maxLength={30} value={data.many} {...wrong('many', errors.many, true)} onChange={(e) => setData('many', e.target.value)} />
                        </Field>
                    </div>
                </Part>

                <section aria-labelledby="types-title" className="rounded-lg border bg-card">
                    <Head2 id="types-title" title="Document types" action="Add a type" onAdd={() => setData('types', [...data.types, newType()])} />
                    {data.types.length === 0
                        ? <p className="border-t px-5 py-4 text-sm text-muted-foreground sm:px-6">None yet.</p>
                        : (
                            <ul aria-labelledby="types-title" className="divide-y border-t">
                                {data.types.map((type, index) => (
                                    <TypePart key={type.id} type={type} at={`types.${index}`} errors={errors} onChange={(change) => setData('types', changed(data.types, type.id, change))} />
                                ))}
                            </ul>
                        )}
                </section>

                <section aria-labelledby="folders-title" className="rounded-lg border bg-card">
                    <Head2 id="folders-title" title="Folders" action="Add a Folder" onAdd={() => setData('folders', [...data.folders, newFolder()])} />
                    {data.folders.length === 0
                        ? <p className="border-t px-5 py-4 text-sm text-muted-foreground sm:px-6">None yet.</p>
                        : (
                            <ul aria-labelledby="folders-title" className="divide-y border-t">
                                {data.folders.map((folder, index) => (
                                    <FolderPart key={folder.id} folder={folder} at={`folders.${index}`} errors={errors} onChange={(change) => setData('folders', changed(data.folders, folder.id, change))} />
                                ))}
                            </ul>
                        )}
                </section>

                {errors.pack && <Alert variant="destructive" className="max-w-prose"><AlertDescription>{errors.pack}</AlertDescription></Alert>}
                {Object.keys(errors).length > 0 && !errors.pack && <p role="alert" className="text-sm text-destructive">The draft was not saved. Put right what is marked above.</p>}
                <div><Button type="submit" disabled={form.processing}>{form.processing ? 'Saving…' : 'Save draft'}</Button></div>
            </form>
            <Publishing pack={pack} dirty={form.isDirty} />
        </>
    );
}

function Head2({ id, title, action, onAdd }: { id: string; title: string; action: string; onAdd: () => void }) {
    return (
        <div className="flex flex-wrap items-center justify-between gap-3 px-5 py-4 sm:px-6">
            <h2 id={id} className="text-base font-semibold">{title}</h2>
            <Button type="button" variant="outline" size="sm" onClick={onAdd}><Plus aria-hidden /> {action}</Button>
        </div>
    );
}

function Part({ title, children }: { title: string; children: ReactNode }) {
    return (
        <section aria-label={title} className="rounded-lg border bg-card p-5 sm:p-6">
            <h2 className="text-base font-semibold">{title}</h2>
            <div className="mt-4 grid max-w-xl gap-4">{children}</div>
        </section>
    );
}

function Check({ id, checked, onChange, children }: { id: string; checked: boolean; onChange: (on: boolean) => void; children: ReactNode }) {
    return (
        <label htmlFor={id} className="flex items-start gap-2 text-sm">
            <input id={id} type="checkbox" checked={checked} onChange={(event) => onChange(event.target.checked)} className="mt-0.5 size-4 shrink-0 accent-primary" />
            {children}
        </label>
    );
}

function TypePart({ type, at, errors, onChange }: { type: TypeRow; at: string; errors: Errors; onChange: (change: Partial<TypeRow> | null) => void }) {
    // One that was just added, or is wrong, is open.
    const isWrong = Object.keys(errors).some((field) => field.startsWith(`${at}.`));
    const [open, setOpen] = useState(type.key === null);
    const id = (field: string) => `${at}.${field}`;
    const name = type.name.trim() || 'New type';
    const text = (field: 'name' | 'aliases' | 'remind_days' | 'keep_years' | 'keep_source', label: string, hint?: string, most = 500) => (
        <Field id={id(field)} label={label} hint={hint} error={errors[id(field)]}>
            <Input id={id(field)} autoComplete="off" maxLength={most} value={type[field]} {...wrong(id(field), errors[id(field)], hint !== undefined)} onChange={(e) => onChange({ [field]: e.target.value })} />
        </Field>
    );
    return (
        <li className="px-5 py-3.5 sm:px-6">
            <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2">
                <div className="min-w-0 basis-60 grow text-sm">
                    <p className="font-medium break-words">{name}</p>
                    <p className="mt-0.5 text-muted-foreground">{typeLine(type)}</p>
                </div>
                <div className="flex gap-2">
                    <Button type="button" variant="outline" size="sm" aria-expanded={open || isWrong} disabled={isWrong} onClick={() => setOpen(!open)}>{open || isWrong ? 'Close' : 'Edit'}<span className="sr-only"> {name}</span></Button>
                    <Button type="button" variant="ghost" size="sm" onClick={() => onChange(null)}>Remove<span className="sr-only"> {name}</span></Button>
                </div>
            </div>
            {(open || isWrong) && (
                <div className="mt-4 grid gap-6 pb-2">
                    <div className="grid max-w-xl gap-4">
                        {text('name', 'Name', undefined, 100)}
                        {text('aliases', 'Aliases', 'Other names people use for it, separated by commas. Up to 10.', 1200)}
                        <Field id={id('sensitivity')} label="Sensitivity label" error={errors[id('sensitivity')]}>
                            <Select value={type.sensitivity || NONE} onValueChange={(value) => onChange({ sensitivity: value === NONE ? '' : value })}>
                                <SelectTrigger id={id('sensitivity')} className="w-full" {...wrong(id('sensitivity'), errors[id('sensitivity')])}><SelectValue /></SelectTrigger>
                                <SelectContent>
                                    <SelectItem value={NONE}>No label</SelectItem>
                                    {SENSITIVITIES.map((one) => <SelectItem key={one.value} value={one.value}>{one.label}</SelectItem>)}
                                </SelectContent>
                            </Select>
                        </Field>
                        <fieldset className="grid gap-2">
                            <legend className="mb-2 text-sm font-medium">When filing</legend>
                            <Check id={id('draft')} checked={type.draft} onChange={(on) => onChange({ draft: on })}>Filed as a Draft</Check>
                            <Check id={id('on_paper')} checked={type.on_paper} onChange={(on) => onChange({ on_paper: on })}>Usually kept on paper</Check>
                            <Check id={id('expires')} checked={type.expires} onChange={(on) => onChange({ expires: on })}>Usually has an expiry date</Check>
                        </fieldset>
                        {text('remind_days', 'Remind before the expiry date', 'Days before, up to three times, such as 60, 30, 7.', 30)}
                        <Field id={id('issue_statuses')} label="Issue statuses" hint="For drawings and plans. One per line." error={errors[id('issue_statuses')]}>
                            <Textarea id={id('issue_statuses')} rows={2} value={type.issue_statuses} {...wrong(id('issue_statuses'), errors[id('issue_statuses')], true)} onChange={(e) => onChange({ issue_statuses: e.target.value })} />
                        </Field>
                    </div>
                    <Fields fields={type.fields} at={at} errors={errors} onChange={(fields) => onChange({ fields })} />
                    <Facts facts={type.facts} at={at} errors={errors} onChange={(facts) => onChange({ facts })} />
                    <fieldset className="grid max-w-xl gap-4">
                        <legend className="mb-3 text-sm font-semibold">Retention suggestion</legend>
                        <p className="-mt-3 text-sm text-muted-foreground">Leave it empty unless our lawyer or tax adviser confirmed the period. Each company decides for itself.</p>
                        <div className="grid gap-4 sm:grid-cols-2">
                            {text('keep_years', 'Years to keep', undefined, 3)}
                            <Field id={id('keep_from')} label="Counted from" error={errors[id('keep_from')]}>
                                <Select value={type.keep_from || NONE} onValueChange={(value) => onChange({ keep_from: value === NONE ? '' : (value as CountFrom) })}>
                                    <SelectTrigger id={id('keep_from')} className="w-full" {...wrong(id('keep_from'), errors[id('keep_from')])}><SelectValue /></SelectTrigger>
                                    <SelectContent>
                                        <SelectItem value={NONE}>No day</SelectItem>
                                        {countFrom('Project').map((one) => <SelectItem key={one.value} value={one.value}>{one.label}</SelectItem>)}
                                    </SelectContent>
                                </Select>
                            </Field>
                        </div>
                        {text('keep_source', 'What requires it', 'The law or issuance, with its section.', 500)}
                    </fieldset>
                </div>
            )}
        </li>
    );
}

function Fields({ fields, at, errors, onChange }: { fields: FieldRow[]; at: string; errors: Errors; onChange: (fields: FieldRow[]) => void }) {
    return (
        <fieldset>
            <legend className="text-sm font-semibold">Fields</legend>
            <ul className="mt-3 grid gap-4">
                {fields.map((field, index) => {
                    const id = (name: string) => `${at}.fields.${index}.${name}`;
                    const name = field.label.trim() || 'new field';
                    return (
                        <li key={field.id} className="grid gap-3 rounded-md border p-3 sm:grid-cols-[1fr_11rem_auto] sm:items-start">
                            <Field id={id('label')} label="Label" error={errors[id('label')]}>
                                <Input id={id('label')} autoComplete="off" maxLength={100} value={field.label} {...wrong(id('label'), errors[id('label')])} onChange={(e) => onChange(changed(fields, field.id, { label: e.target.value }))} />
                            </Field>
                            <Field id={id('kind')} label="Kind" error={errors[id('kind')]}>
                                <Select value={field.kind} onValueChange={(kind) => onChange(changed(fields, field.id, { kind }))}>
                                    <SelectTrigger id={id('kind')} className="w-full" {...wrong(id('kind'), errors[id('kind')])}><SelectValue /></SelectTrigger>
                                    <SelectContent>{KINDS.map((kind) => <SelectItem key={kind.value} value={kind.value}>{kind.label}</SelectItem>)}</SelectContent>
                                </Select>
                            </Field>
                            <div className="flex gap-1 sm:pt-5.5">
                                <Button type="button" variant="ghost" size="icon" disabled={index === 0} aria-label={`Move ${name} up`} onClick={() => onChange(moved(fields, index, -1))}><ArrowUp aria-hidden /></Button>
                                <Button type="button" variant="ghost" onClick={() => onChange(changed(fields, field.id, null))}>Remove<span className="sr-only"> {name}</span></Button>
                            </div>
                            {field.kind === 'choice' && (
                                <div className="sm:col-span-2">
                                    <Field id={id('options')} label="Choices" hint="One per line." error={errors[id('options')]}>
                                        <Textarea id={id('options')} rows={3} value={field.options} {...wrong(id('options'), errors[id('options')], true)} onChange={(e) => onChange(changed(fields, field.id, { options: e.target.value }))} />
                                    </Field>
                                </div>
                            )}
                        </li>
                    );
                })}
            </ul>
            <Button type="button" variant="outline" size="sm" className="mt-3" onClick={() => onChange([...fields, newField()])}><Plus aria-hidden /> Add a field</Button>
        </fieldset>
    );
}

function Facts({ facts, at, errors, onChange }: { facts: FactRow[]; at: string; errors: Errors; onChange: (facts: FactRow[]) => void }) {
    return (
        <fieldset>
            <legend className="text-sm font-semibold">Usual Facts</legend>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">What it says of a Contact or a Project, and from when: a lease says the rent and the tenant.</p>
            <ul className="mt-3 grid gap-4">
                {facts.map((fact, index) => {
                    const id = (name: string) => `${at}.facts.${index}.${name}`;
                    const change = (now: Partial<FactRow> | null) => onChange(changed(facts, fact.id, now));
                    return (
                        <li key={fact.id} className="grid gap-3 rounded-md border p-3 sm:grid-cols-[1fr_11rem_auto] sm:items-start">
                            <Field id={id('name')} label="What it is" error={errors[id('name')]}>
                                <Input id={id('name')} autoComplete="off" maxLength={100} value={fact.name} {...wrong(id('name'), errors[id('name')])} onChange={(e) => change({ name: e.target.value })} />
                            </Field>
                            <Field id={id('kind')} label="Kind of value" error={errors[id('kind')]}>
                                <Select value={fact.kind} onValueChange={(kind) => change({ kind: kind as FactKind })}>
                                    <SelectTrigger id={id('kind')} className="w-full"><SelectValue /></SelectTrigger>
                                    <SelectContent>{FACT_KINDS.map((kind) => <SelectItem key={kind.value} value={kind.value}>{kind.label}</SelectItem>)}</SelectContent>
                                </Select>
                            </Field>
                            <Button type="button" variant="ghost" className="justify-self-start sm:mt-5.5" onClick={() => change(null)}>Remove<span className="sr-only"> {fact.name.trim() || 'new usual Fact'}</span></Button>
                            {fact.kind === 'number' && (
                                <Field id={id('unit')} label="Unit (optional)" hint="Such as sq m." error={errors[id('unit')]}>
                                    <Input id={id('unit')} autoComplete="off" maxLength={30} value={fact.unit} {...wrong(id('unit'), errors[id('unit')], true)} onChange={(e) => change({ unit: e.target.value })} />
                                </Field>
                            )}
                            <div className="sm:col-span-3"><Check id={id('several')} checked={fact.several} onChange={(several) => change({ several })}>Several can be true at once, such as two tenants</Check></div>
                        </li>
                    );
                })}
            </ul>
            <Button type="button" variant="outline" size="sm" className="mt-3" onClick={() => onChange([...facts, newFact()])}><Plus aria-hidden /> Add a usual Fact</Button>
        </fieldset>
    );
}

function FolderPart({ folder, at, errors, onChange }: { folder: FolderRow; at: string; errors: Errors; onChange: (change: Partial<FolderRow> | null) => void }) {
    const { inside } = folder;
    const row = (id: string, label: string, name: string, onName: (name: string) => void, onRemove: () => void) => (
        <div className="flex items-start gap-2">
            <div className="min-w-0 grow">
                <Field id={id} label={label} error={errors[id]}>
                    <Input id={id} autoComplete="off" maxLength={100} value={name} {...wrong(id, errors[id])} onChange={(e) => onName(e.target.value)} />
                </Field>
            </div>
            <Button type="button" variant="ghost" className="mt-5.5" onClick={onRemove}>Remove<span className="sr-only"> {name.trim() || 'new Folder'}</span></Button>
        </div>
    );
    return (
        <li className="grid max-w-xl gap-3 px-5 py-4 sm:px-6">
            {row(`${at}.name`, 'Folder', folder.name, (name) => onChange({ name }), () => onChange(null))}
            {inside.length > 0 && (
                <div className="grid gap-3 pl-6">
                    {inside.map((sub, index) => (
                        <div key={sub.id}>{row(`${at}.inside.${index}.name`, 'Inside it', sub.name, (name) => onChange({ inside: changed(inside, sub.id, { name }) }), () => onChange({ inside: changed(inside, sub.id, null) }))}</div>
                    ))}
                </div>
            )}
            <div className="pl-6"><Button type="button" variant="ghost" size="sm" onClick={() => onChange({ inside: [...inside, { id: nextId(), key: null, name: '' }] })}><Plus aria-hidden /> Add one inside</Button></div>
        </li>
    );
}

function Publishing({ pack, dirty }: { pack: Shown; dirty: boolean }) {
    const reentry = useReentry();
    const [busy, setBusy] = useState(false);
    const [refusal, setRefusal] = useState<string | null>(null);

    function send(what: string, method: 'post' | 'delete' = 'post') {
        router.visit(`/console/packs/${pack.id}${what}`, {
            method,
            data: what === '/publish' ? { edits: pack.edits } : {},
            preserveScroll: true,
            // The password may be asked for, over this page as it is.
            preserveState: true,
            onStart: () => { setBusy(true); setRefusal(null); },
            onFinish: () => setBusy(false),
            onError: (errors) => { if (!reentry.askIfNeeded(errors, () => send(what, method))) setRefusal(errors.pack ?? 'That did not work. Reload the page and try again.'); },
        });
    }

    return (
        <section aria-labelledby="publish-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
            <h2 id="publish-title" className="text-base font-semibold">Publish</h2>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                {dirty ? 'Save the draft first.' : pack.changed ? 'Companies can switch it on, and those that have it see what is new. A version never changes afterwards.' : 'Companies see all that is saved here.'}
            </p>
            {refusal && <p role="alert" className="mt-3 text-sm text-destructive">{refusal}</p>}
            <div className="mt-4 flex flex-wrap gap-2">
                <Button disabled={busy || dirty || !pack.changed} onClick={() => send('/publish')}>Publish version {(pack.number ?? 0) + 1}</Button>
                {pack.number === null
                    ? <Button variant="outline" disabled={busy} onClick={() => send('', 'delete')}>Delete pack</Button>
                    : pack.withdrawn
                        ? <Button variant="outline" disabled={busy} onClick={() => send('/offer')}>Offer it again</Button>
                        : <Button variant="outline" disabled={busy} onClick={() => send('/withdraw')}>Stop offering it</Button>}
            </div>
            {reentry.dialog}
        </section>
    );
}
