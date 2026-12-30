// Which Facts a Document type usually says (W14.13, D-224), on the Document
// types page: the list, and the form that adds and changes one. A help for
// whoever records Facts, never a rule.
import { router, useForm } from '@inertiajs/react';
import { Plus } from 'lucide-react';
import { type FormEvent, useCallback, useEffect, useId, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Field, wrong } from '@/components/form-field';
import { InPlace, useOneOpen } from '@/components/in-place';
import { useProjectWord } from '@/components/project-parts';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { FormButtons } from '@/components/version-actions';
import { type FactKind, KINDS, type ListedFact, usualLine } from '@/lib/facts';
import type { DocumentType } from '@/types';

export function UsualFacts({ type, facts }: { type: DocumentType; facts: ListedFact[] }) {
    const { many } = useProjectWord();
    const title = useRef<HTMLHeadingElement>(null);
    const fallback = useCallback(() => title.current, []);
    const { open, toggle, close } = useOneOpen<string>(fallback);
    const url = `/document-types/${type.id}/facts`;

    return (
        <section aria-labelledby="usual-facts-title" className="border-t p-5 sm:p-6">
            <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                    <h3 id="usual-facts-title" ref={title} tabIndex={-1} className="text-base font-semibold outline-none">Usual Facts</h3>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        What such a Document says of your Contacts and {many}, and from when. Its page offers these to whoever records Facts. None is required, and others can be recorded too.
                    </p>
                </div>
                {open !== 'new' && <Button variant="outline" size="sm" aria-expanded={false} onClick={() => toggle('new')}><Plus aria-hidden /> Add usual Fact</Button>}
            </div>
            {open === 'new' && <InPlace as="h4" title={`New usual Fact for ${type.name}`} onClose={close}><UsualForm url={url} onClose={close} /></InPlace>}
            {facts.length === 0 ? (
                <p className="mt-4 rounded-md border border-dashed px-4 py-3 text-sm text-muted-foreground">None yet. A lease, for example, says the monthly rent, the owner and the tenant.</p>
            ) : (
                <ul className="mt-4 divide-y rounded-lg border">
                    {facts.map((fact) => (
                        <li key={fact.id} className="px-4 py-3">
                            <div className="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-start">
                                <div className="min-w-0">
                                    <p className="text-sm font-medium break-words">{fact.name}</p>
                                    <p className="text-xs break-words text-muted-foreground">{usualLine(fact)}</p>
                                </div>
                                <div className="flex flex-wrap items-center gap-1.5">
                                    <Button variant="outline" size="sm" aria-expanded={open === `edit:${fact.id}`} aria-label={`Edit ${fact.name}`} onClick={() => toggle(`edit:${fact.id}`)}>Edit</Button>
                                    <Button variant="ghost" size="sm" aria-expanded={open === `remove:${fact.id}`} aria-label={`Remove ${fact.name}`} onClick={() => toggle(`remove:${fact.id}`)}>Remove</Button>
                                </div>
                            </div>
                            {open === `edit:${fact.id}` && <InPlace as="h4" title={`Edit ${fact.name}`} hint="Facts recorded before stay as they are." onClose={close}><UsualForm url={`${url}/${fact.id}`} fact={fact} onClose={close} /></InPlace>}
                            {open === `remove:${fact.id}` && <Remove url={`${url}/${fact.id}`} name={fact.name} onClose={close} />}
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
}

function UsualForm({ url, fact, onClose }: { url: string; fact?: ListedFact; onClose: () => void }) {
    const id = useId();
    const form = useForm({ name: fact?.name ?? '', kind: (fact?.kind ?? 'text') as FactKind, unit: fact?.unit ?? '', several: fact?.several ?? false });
    const { data, errors } = form;
    const first = useRef<HTMLInputElement>(null);
    useEffect(() => first.current?.focus(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(url, { preserveScroll: true, onSuccess: onClose, onError: () => first.current?.focus() });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <Field id={`${id}-name`} label="What it is" error={errors.name} hint="Such as Monthly rent, Owner or Permit number.">
                <Input id={`${id}-name`} ref={first} value={data.name} maxLength={100} autoComplete="off" {...wrong(`${id}-name`, errors.name, true)} onChange={(e) => form.setData('name', e.target.value)} />
            </Field>
            <Field id={`${id}-kind`} label="Kind of value" error={errors.kind}>
                <Select value={data.kind} onValueChange={(kind) => form.setData('kind', kind as FactKind)}>
                    <SelectTrigger id={`${id}-kind`} className="w-full"><SelectValue /></SelectTrigger>
                    <SelectContent>{KINDS.map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
                </Select>
            </Field>
            {data.kind === 'number' && (
                <Field id={`${id}-unit`} label="Unit (optional)" error={errors.unit} hint="Such as sq m or units.">
                    <Input id={`${id}-unit`} value={data.unit} maxLength={30} autoComplete="off" {...wrong(`${id}-unit`, errors.unit, true)} onChange={(e) => form.setData('unit', e.target.value)} />
                </Field>
            )}
            <label htmlFor={`${id}-several`} className="flex items-start gap-2 text-sm">
                <input id={`${id}-several`} type="checkbox" checked={data.several} aria-describedby={`${id}-several-note`} onChange={(e) => form.setData('several', e.target.checked)} className="mt-0.5 size-4 shrink-0 accent-primary" />
                <span>Several can be true at once<span id={`${id}-several-note`} className="block text-xs text-muted-foreground">Such as two tenants of one unit. Otherwise a second one is asked about: did it change, or was the first one wrong?</span></span>
            </label>
            <FormButtons busy={form.processing} submitLabel={fact ? 'Save' : 'Add usual Fact'} busyLabel={fact ? 'Saving…' : 'Adding…'} onClose={onClose} />
        </form>
    );
}

function Remove({ url, name, onClose }: { url: string; name: string; onClose: () => void }) {
    const [busy, setBusy] = useState(false);
    const [failed, setFailed] = useState(false);
    const first = useRef<HTMLButtonElement>(null);
    useEffect(() => first.current?.focus(), []);

    function remove() {
        setFailed(false);
        router.delete(url, { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false), onSuccess: onClose, onError: () => setFailed(true) });
    }

    return (
        <InPlace as="h4" title={`Remove ${name} from the list?`} hint="It is offered no more. Facts recorded before stay." onClose={onClose}>
            {failed && <FieldError message="It could not be removed. Try again." />}
            <div className="flex flex-wrap gap-2">
                <Button ref={first} variant="outline" size="sm" disabled={busy} onClick={remove}>{busy ? 'Removing…' : 'Remove'}</Button>
                <Button variant="ghost" size="sm" disabled={busy} onClick={onClose}>Cancel</Button>
            </div>
        </InPlace>
    );
}
