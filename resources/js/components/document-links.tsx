// The Contacts and Projects a Document is linked to (W6.3, D-179): the list
// on its page, the form that adds one, and the rows of the filing panel.
import { Link, router, useForm } from '@inertiajs/react';
import { type FormEvent, useEffect, useId, useRef, useState } from 'react';
import { ContactPicker } from '@/components/contact-picker';
import { FieldError } from '@/components/field-error';
import { Field } from '@/components/form-field';
import { useProjectWord } from '@/components/project-parts';
import { RecordPicker } from '@/components/record-picker';
import { Button } from '@/components/ui/button';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { FormButtons } from '@/components/version-actions';
import { formatDate } from '@/lib/format';
import { byType, type ChosenLink, type DocumentLink, type FoundProject, type LinkTo, type LinkType, MOST_WHILE_FILING, NO_LINK, pointTo, projectChoices, recordUrl, typesFor } from '@/lib/links';

export function LinkList({ document, links, canRemove, onRemoved }: { document: string; links: DocumentLink[]; canRemove: boolean; onRemoved: () => void }) {
    const [removing, setRemoving] = useState<string | null>(null);

    function remove(id: string) {
        router.delete(`/documents/${document}/links/${id}`, {
            preserveScroll: true,
            onStart: () => setRemoving(id),
            onSuccess: onRemoved,
            onFinish: () => setRemoving(null),
        });
    }

    return (
        <dl className="mt-3 grid gap-4 text-sm">
            {byType(links).map(({ type, links: those }) => (
                <div key={type}>
                    <dt className="text-xs break-words text-muted-foreground">{type}</dt>
                    {those.map((link) => (
                        <dd key={link.id} className="mt-1.5 flex items-start justify-between gap-2">
                            <div className="min-w-0">
                                {link.deleted_at === null
                                    ? <Link href={recordUrl(link)} className="font-medium break-words text-primary underline-offset-4 hover:underline">{link.name}</Link>
                                    : <span className="font-medium break-words">{link.name}</span>}
                                {(link.code || link.deleted_at) && (
                                    <p className="text-xs break-words text-muted-foreground">
                                        {[link.code, link.deleted_at && `Deleted ${formatDate(link.deleted_at)}`].filter(Boolean).join(' · ')}
                                    </p>
                                )}
                            </div>
                            {canRemove && (
                                <Button variant="ghost" size="sm" className="-mt-1.5 -mr-2 shrink-0" disabled={removing !== null} aria-label={`Remove, ${type} ${link.name}`} onClick={() => remove(link.id)}>
                                    {removing === link.id ? 'Removing…' : 'Remove'}
                                </Button>
                            )}
                        </dd>
                    ))}
                </div>
            ))}
        </dl>
    );
}

export function LinkForm({ document, types, onClose }: { document: string; types: LinkType[]; onClose: () => void }) {
    const form = useForm<ChosenLink>(NO_LINK);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/documents/${document}/links`, { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <LinkFields link={form.data} types={types} errors={form.errors} first onChange={(link) => form.setData(link)} />
            <FormButtons busy={form.processing} submitLabel="Add" busyLabel="Adding…" onClose={onClose} />
        </form>
    );
}

/** The Links of a Document being filed: none at first. `errors` are the form's, by `links.0.id`. */
export function FilingLinks({ names, links, types, errors, onChange }: { /** The names of those the person did not add a row for, by what they link to. */ names: Record<string, string>; links: ChosenLink[]; types: LinkType[]; errors: Record<string, string | undefined>; onChange: (links: ChosenLink[]) => void }) {
    // A row keeps its own boxes when one before it goes.
    const [keys, setKeys] = useState(() => links.map((_, i) => -1 - i));
    // One that was put in from elsewhere on the form (W14.2).
    if (links.length > keys.length) {
        const lowest = Math.min(0, ...keys);
        setKeys([...keys, ...links.slice(keys.length).map((_, i) => lowest - 1 - i)]);
    }
    const next = useRef(0);
    const add = useRef<HTMLButtonElement>(null);

    function addRow() {
        next.current += 1;
        setKeys([...keys, next.current]);
        onChange([...links, NO_LINK]);
    }

    function removeRow(place: number) {
        setKeys(keys.filter((_, i) => i !== place));
        onChange(links.filter((_, i) => i !== place));
        add.current?.focus();
    }

    return (
        <div className="space-y-3">
            {links.map((link, place) => (
                <fieldset key={keys[place]} className="grid gap-3 rounded-md border p-3">
                    <legend className="px-1 text-xs font-medium text-muted-foreground">Link {place + 1}</legend>
                    <LinkFields link={link} types={types} name={(keys[place] ?? 0) <= 0 ? names[link.id] ?? '' : ''} first={(keys[place] ?? 0) > 0} errors={{ id: errors[`links.${place}.id`], link_type: errors[`links.${place}.link_type`] }}
                        onChange={(changed) => onChange(links.map((one, i) => (i === place ? changed : one)))} />
                    <Button type="button" variant="ghost" size="sm" className="-ml-3 w-fit" onClick={() => removeRow(place)}>Remove link {place + 1}</Button>
                </fieldset>
            ))}
            <FieldError message={errors.links} />
            <Button ref={add} type="button" variant="outline" size="sm" disabled={links.length >= MOST_WHILE_FILING} onClick={addRow}>
                {links.length === 0 ? 'Add a link' : 'Add another link'}
            </Button>
        </div>
    );
}

function LinkFields({ link, types, name = '', errors, first = false, onChange }: { link: ChosenLink; types: LinkType[]; name?: string; errors: Partial<Record<'to' | 'id' | 'link_type', string | undefined>>; /** Focus starts here. */ first?: boolean; onChange: (link: ChosenLink) => void }) {
    const id = useId();
    const { one, many } = useProjectWord();
    const start = useRef<HTMLButtonElement>(null);
    useEffect(() => {
        if (first) start.current?.focus();
    }, [first]);
    const offered = typesFor(types, link.to);
    const isContact = link.to === 'contact';
    // Filled in for them, all but how it belongs: that is easy to miss.
    const missing = name !== '' && link.link_type === '' ? 'Choose how it belongs.' : undefined;
    const typeHint = offered.length === 0 ? `No Link type is for ${isContact ? 'Contacts' : many}. A company admin can add one.` : missing;

    return (
        <>
            <Field id={`${id}-to`} label="Link to" error={errors.to}>
                <Select value={link.to} onValueChange={(to) => onChange(pointTo(link, to as LinkTo, types))}>
                    <SelectTrigger id={`${id}-to`} ref={start} className="w-full"><SelectValue /></SelectTrigger>
                    <SelectContent>
                        <SelectItem value="contact">Contact</SelectItem>
                        <SelectItem value="project">{one}</SelectItem>
                    </SelectContent>
                </Select>
            </Field>
            <Field id={`${id}-type`} label="How it belongs" error={errors.link_type} hint={typeHint}>
                <Select value={link.link_type} onValueChange={(link_type) => onChange({ ...link, link_type })}>
                    <SelectTrigger id={`${id}-type`} className="w-full" aria-invalid={!!errors.link_type || undefined} aria-describedby={errors.link_type || typeHint ? `${id}-type-note` : undefined}><SelectValue placeholder="Such as Contract of" /></SelectTrigger>
                    <SelectContent>
                        {offered.map((type) => <SelectItem key={type.id} value={type.id}>{type.name}</SelectItem>)}
                    </SelectContent>
                </Select>
            </Field>
            <Field id={`${id}-id`} label={isContact ? 'Contact' : one} error={errors.id} hint={isContact ? 'Type part of the name.' : 'Type part of the name or code.'}>
                {isContact
                    ? <ContactPicker key="contact" id={`${id}-id`} contact={name && link.id} name={name} error={errors.id} onChange={(chosen) => onChange({ ...link, id: chosen })} />
                    : <RecordPicker<FoundProject> key="project" id={`${id}-id`} chosen={name && link.id} name={name} error={errors.id} from="/projects/find" offer={projectChoices} onChange={(chosen) => onChange({ ...link, id: chosen })}
                        none={`Nothing in ${many} has this in its name or code. Add it there first.`} failed={`${many} could not be looked up. Check your connection and type again.`} />}
            </Field>
        </>
    );
}
