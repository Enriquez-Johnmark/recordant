// The Link types page (W6.3, D-179): company admins only. How a Document can
// belong to a Contact or a Project. A type is renamed or retired, never
// deleted, since Documents may have it; the page never says how many do, as
// some of those may be closed to the admin (D-056). No password re-entry: a
// type changes nobody's access.
import { Head, router, useForm } from '@inertiajs/react';
import { Plus } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { FlashStatus } from '@/components/flash-status';
import { Field, wrong } from '@/components/form-field';
import { InPlace, useOneOpen } from '@/components/in-place';
import { useProjectWord } from '@/components/project-parts';
import { TypeTabs } from '@/components/type-tabs';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { FormButtons } from '@/components/version-actions';
import CompanyLayout from '@/layouts/CompanyLayout';
import { type LinkType, usedFor } from '@/lib/links';

const newTypeButton = () => document.querySelector<HTMLElement>('[data-new-type]');

export default function Index({ link_types }: { link_types: LinkType[] }) {
    const { open, toggle, close } = useOneOpen<string>(newTypeButton);
    const { many } = useProjectWord();
    const offered = link_types.filter((type) => !type.retired);
    const retired = link_types.filter((type) => type.retired);
    const row = (type: LinkType) => <TypeRow key={type.id} type={type} renaming={open === type.id} onRename={() => toggle(type.id)} onClose={close} />;

    return (
        <CompanyLayout>
            <Head title="Link types" />

            <div className="flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">Link types</h1>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">How a Document can belong to your Contacts and {many}.</p>
                </div>
                <Button data-new-type aria-expanded={open === 'new'} onClick={() => toggle('new')}><Plus aria-hidden /> New link type</Button>
            </div>

            <TypeTabs current="/link-types" />
            <FlashStatus />

            {open === 'new' && (
                <InPlace as="h2" title="New link type" hint="Word it so it reads well before a name, such as “Contract of”." onClose={close}>
                    <NewType onClose={close} />
                </InPlace>
            )}

            {offered.length > 0
                ? <ul aria-label="Link types" className="mt-6 divide-y rounded-lg border bg-card">{offered.map(row)}</ul>
                : <p className="mt-6 rounded-lg border bg-card p-5 text-sm text-muted-foreground">No link type is offered, so nobody can add a link. Add one, or bring one back.</p>}

            {retired.length > 0 && (
                <details className="mt-6 rounded-lg border bg-card">
                    <summary className="cursor-pointer px-4 py-3 text-sm font-medium text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring sm:px-5">
                        Retired ({retired.length})
                    </summary>
                    <ul aria-label="Retired link types" className="divide-y border-t">{retired.map(row)}</ul>
                </details>
            )}
        </CompanyLayout>
    );
}

function TypeRow({ type, renaming, onRename, onClose }: { type: LinkType; renaming: boolean; onRename: () => void; onClose: () => void }) {
    const { many } = useProjectWord();
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);

    function retire() {
        router.post(`/link-types/${type.id}/retired`, { retired: type.retired ? 'no' : 'yes' }, {
            preserveScroll: true,
            onStart: () => {
                setBusy(true);
                setProblem(null);
            },
            // The row moves to the other list, and its button with it.
            onSuccess: () => requestAnimationFrame(() => newTypeButton()?.focus()),
            onError: (errors) => setProblem(Object.values(errors)[0] ?? 'That didn’t work. Reload the page and try again.'),
            onFinish: () => setBusy(false),
        });
    }

    return (
        <li className="px-4 py-3 sm:px-5">
            <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2">
                <div className="min-w-0 basis-60 grow">
                    <p className="text-sm font-medium break-words">{type.name}</p>
                    <p className="text-xs text-muted-foreground">For {usedFor(type, many)}</p>
                </div>
                <div className="flex gap-2">
                    {!type.retired && <Button variant="outline" size="sm" aria-expanded={renaming} onClick={onRename}>Rename<span className="sr-only"> {type.name}</span></Button>}
                    <Button variant={type.retired ? 'outline' : 'ghost'} size="sm" disabled={busy} onClick={retire}>
                        {type.retired ? 'Bring back' : 'Retire'}<span className="sr-only"> {type.name}</span>
                    </Button>
                </div>
            </div>
            <FieldError message={problem ?? undefined} />
            {renaming && <Rename type={type} onClose={onClose} />}
        </li>
    );
}

function Rename({ type, onClose }: { type: LinkType; onClose: () => void }) {
    const form = useForm({ name: type.name });
    const input = useRef<HTMLInputElement>(null);
    const id = `rename-${type.id}`;
    useEffect(() => input.current?.select(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/link-types/${type.id}`, { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <InPlace as="h3" title={`Rename ${type.name}`} hint="Every Document that has it shows the new name." onClose={onClose}>
            <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-sm">
                <Field id={id} label="Name" error={form.errors.name}>
                    <Input ref={input} id={id} maxLength={60} autoComplete="off" value={form.data.name} {...wrong(id, form.errors.name)} onChange={(e) => form.setData('name', e.target.value)} />
                </Field>
                <FormButtons busy={form.processing} submitLabel="Save name" busyLabel="Saving…" onClose={onClose} />
            </form>
        </InPlace>
    );
}

function NewType({ onClose }: { onClose: () => void }) {
    const { many } = useProjectWord();
    const form = useForm({ name: '', for_contacts: true, for_projects: true });
    const { data, setData, errors } = form;
    const input = useRef<HTMLInputElement>(null);
    useEffect(() => input.current?.focus(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/link-types', { preserveScroll: true, onSuccess: onClose });
    }

    const kind = (key: 'for_contacts' | 'for_projects', label: string) => (
        <label htmlFor={key} className="flex w-fit items-center gap-2 text-sm">
            <input type="checkbox" id={key} checked={data[key]} onChange={(e) => setData(key, e.target.checked)} className="size-4 accent-primary" />
            {label}
        </label>
    );

    return (
        <form onSubmit={submit} noValidate className="grid gap-5 sm:max-w-sm">
            <Field id="type-name" label="Name" error={errors.name}>
                <Input ref={input} id="type-name" maxLength={60} autoComplete="off" value={data.name} {...wrong('type-name', errors.name)} onChange={(e) => setData('name', e.target.value)} />
            </Field>
            <fieldset aria-describedby="type-for-note" className="grid gap-2">
                <legend className="mb-2 text-sm font-medium">Used for</legend>
                {kind('for_contacts', 'Contacts')}
                {kind('for_projects', many)}
                <div id="type-for-note">
                    {'used_for' in errors ? <FieldError message={String(errors.used_for)} /> : <p className="text-xs text-muted-foreground">This cannot be changed later.</p>}
                </div>
            </fieldset>
            <FormButtons busy={form.processing} submitLabel="Add type" busyLabel="Adding…" onClose={onClose} />
        </form>
    );
}
