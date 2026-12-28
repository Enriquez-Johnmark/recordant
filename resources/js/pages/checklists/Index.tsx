// The Checklists page (W10.3, D-231): company admins only. The Document types
// a Contact or a Project should have; its own page says which are missing. No
// password re-entry: a list changes nobody's access.
import { Head, router, useForm } from '@inertiajs/react';
import { Plus } from 'lucide-react';
import { type FormEvent, useCallback, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { FlashStatus } from '@/components/flash-status';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { InPlace, useOneOpen } from '@/components/in-place';
import { useProjectWord } from '@/components/project-parts';
import { TypeTabs } from '@/components/type-tabs';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { FormButtons } from '@/components/version-actions';
import CompanyLayout from '@/layouts/CompanyLayout';
import type { Checklist } from '@/lib/requests';

type Type = { id: string; name: string };

const newButton = () => document.querySelector<HTMLElement>('[data-new-checklist]');

export default function Index({ checklists, document_types: types }: { checklists: Checklist[]; document_types: Type[] }) {
    const { open, toggle, close } = useOneOpen<string>(newButton);
    const { many } = useProjectWord();
    const groups = [
        { title: 'For Contacts', lists: checklists.filter((list) => list.is_for === 'contact') },
        { title: `For ${many}`, lists: checklists.filter((list) => list.is_for === 'project') },
    ].filter(({ lists }) => lists.length > 0);

    return (
        <CompanyLayout>
            <Head title="Checklists" />

            <div className="flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">Checklists</h1>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">The Document types a Contact or one of your {many} should have. Give it a list on its page to see what is missing.</p>
                </div>
                <Button data-new-checklist aria-expanded={open === 'new'} onClick={() => toggle('new')}><Plus aria-hidden /> New checklist</Button>
            </div>

            <TypeTabs current="/checklists" />
            <FlashStatus />

            {open === 'new' && <InPlace as="h2" title="New checklist" onClose={close}><ListForm list={null} types={types} onClose={close} /></InPlace>}

            {groups.map(({ title, lists }) => (
                <section key={title} aria-label={title} className="mt-6">
                    <h2 className="text-base font-semibold">{title}</h2>
                    <ul aria-label={title} className="mt-3 divide-y rounded-lg border bg-card">
                        {lists.map((list) => <ListRow key={list.id} list={list} types={types} open={open} onToggle={toggle} onClose={close} />)}
                    </ul>
                </section>
            ))}
            {groups.length === 0 && open !== 'new' && <p className="mt-6 rounded-lg border bg-card p-5 text-sm text-muted-foreground">No checklists yet. A supplier may need a contract and its permits; add a list of those to see who is missing one.</p>}
        </CompanyLayout>
    );
}

function ListRow({ list, types, open, onToggle, onClose }: { list: Checklist; types: Type[]; open: string | null; onToggle: (name: string) => void; onClose: () => void }) {
    const removing = `delete-${list.id}`;
    return (
        <li className="px-4 py-3 sm:px-5">
            <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-2">
                <div className="min-w-0 basis-60 grow">
                    <p className="text-sm font-medium break-words">{list.name}</p>
                    <p className="mt-0.5 text-sm break-words text-muted-foreground">{list.types.map(({ name, retired }) => (retired ? `${name} (retired)` : name)).join(', ')}</p>
                </div>
                <div className="flex gap-2">
                    <Button variant="outline" size="sm" aria-expanded={open === list.id} onClick={() => onToggle(list.id)}>Edit<span className="sr-only"> {list.name}</span></Button>
                    <Button variant="ghost" size="sm" aria-expanded={open === removing} onClick={() => onToggle(removing)}>Delete<span className="sr-only"> {list.name}</span></Button>
                </div>
            </div>
            {open === list.id && <InPlace title={`Edit ${list.name}`} hint="Changes it for everything that has it." onClose={onClose}><ListForm list={list} types={types} onClose={onClose} /></InPlace>}
            {open === removing && <InPlace title={`Delete ${list.name}?`} hint="Whatever has it has no checklist then. No Document changes." onClose={onClose}><ConfirmDelete list={list} onClose={onClose} /></InPlace>}
        </li>
    );
}

function ConfirmDelete({ list, onClose }: { list: Checklist; onClose: () => void }) {
    const [busy, setBusy] = useState(false);
    const first = useCallback((button: HTMLButtonElement | null) => button?.focus(), []);
    return (
        <div className="flex flex-wrap gap-2">
            <Button ref={first} disabled={busy} onClick={() => router.delete(`/checklists/${list.id}`, { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false), onSuccess: onClose })}>{busy ? 'Deleting…' : 'Delete checklist'}</Button>
            <Button variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button>
        </div>
    );
}

function ListForm({ list, types, onClose }: { list: Checklist | null; types: Type[]; onClose: () => void }) {
    const { one, many } = useProjectWord();
    const form = useForm<{ name: string; is_for: Checklist['is_for']; types: string[] }>({ name: list?.name ?? '', is_for: list?.is_for ?? 'contact', types: list?.types.map(({ id }) => id) ?? [] });
    const { data, setData, errors } = form;
    const element = useRef<HTMLFormElement>(null);
    const input = useRef<HTMLInputElement>(null);
    const toFirstWrong = useFirstWrong(element);
    const id = `checklist-${list?.id ?? 'new'}`;
    // A retired type stays on a list that has it, until it is taken off.
    const choices = [...types, ...(list?.types.filter(({ retired }) => retired) ?? []).map((type) => ({ id: type.id, name: `${type.name} (retired)` }))].toSorted((a, b) => a.name.localeCompare(b.name));
    // One refused of the types is in the answer by its place in the list.
    const typesError = errors.types ?? Object.entries(errors).find(([field]) => field.startsWith('types'))?.[1];
    useEffect(() => input.current?.focus(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(list ? `/checklists/${list.id}` : '/checklists', { preserveScroll: true, onSuccess: onClose, onError: toFirstWrong });
    }

    return (
        <form ref={element} onSubmit={submit} noValidate className="grid gap-5">
            <div className="grid gap-5 sm:max-w-sm">
                <Field id={`${id}-name`} label="Name" error={errors.name}>
                    <Input ref={input} id={`${id}-name`} maxLength={100} autoComplete="off" value={data.name} {...wrong(`${id}-name`, errors.name)} onChange={(e) => setData('name', e.target.value)} />
                </Field>
                {!list && (
                    <fieldset aria-describedby={`${id}-for-note`} className="grid gap-2">
                        <legend className="mb-2 text-sm font-medium">For</legend>
                        {([['contact', 'A Contact'], ['project', `One of your ${many}`]] as const).map(([value, label]) => (
                            <label key={value} htmlFor={`${id}-${value}`} className="flex w-fit items-center gap-2 text-sm">
                                <input type="radio" id={`${id}-${value}`} name="is_for" checked={data.is_for === value} onChange={() => setData('is_for', value)} className="size-4 accent-primary" />
                                {label}
                            </label>
                        ))}
                        <p id={`${id}-for-note`} className="text-xs text-muted-foreground">This cannot be changed later.</p>
                    </fieldset>
                )}
            </div>
            <fieldset aria-describedby={typesError ? `${id}-types-note` : undefined}>
                <legend className="mb-3 text-sm font-medium">Document types a {data.is_for === 'contact' ? 'Contact' : one} should have</legend>
                <div className="grid gap-x-6 gap-y-2.5 sm:grid-cols-2 lg:grid-cols-3">
                    {choices.map((type, at) => (
                        <label key={type.id} htmlFor={`${id}-${type.id}`} className="flex min-w-0 items-start gap-2 text-sm">
                            <input type="checkbox" id={`${id}-${type.id}`} checked={data.types.includes(type.id)} aria-invalid={typesError && at === 0 ? true : undefined}
                                onChange={(e) => setData('types', e.target.checked ? [...data.types, type.id] : data.types.filter((other) => other !== type.id))} className="mt-0.5 size-4 shrink-0 accent-primary" />
                            <span className="min-w-0 break-words">{type.name}</span>
                        </label>
                    ))}
                </div>
                {typesError && <div id={`${id}-types-note`} className="mt-2"><FieldError message={typesError} /></div>}
            </fieldset>
            <FormButtons busy={form.processing} submitLabel={list ? 'Save checklist' : 'Add checklist'} busyLabel="Saving…" onClose={onClose} />
        </form>
    );
}
