// Related documents on a Document's page (W9.2, D-166): what amends,
// replaces or is attached to it, and the other way round. The server sends
// only those the person can open, and nothing here may hint at more.
import { Link, router, useForm } from '@inertiajs/react';
import { type FormEvent, useEffect, useId, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { FormButtons } from '@/components/version-actions';
import { aboutDocument, byRelation, findDocuments, type KnownDocument, type Relation, RELATIONS, type RelatedDocument } from '@/lib/related';

export function RelatedList({ document, related, onRemoved }: { document: string; related: RelatedDocument[]; onRemoved: () => void }) {
    const [removing, setRemoving] = useState<string | null>(null);

    function remove(id: string) {
        router.delete(`/documents/${document}/related/${id}`, {
            preserveScroll: true,
            onStart: () => setRemoving(id),
            onSuccess: onRemoved,
            onFinish: () => setRemoving(null),
        });
    }

    return (
        <dl className="mt-3 grid gap-4 text-sm">
            {byRelation(related).map(({ relation, documents }) => (
                <div key={relation}>
                    <dt className="text-xs text-muted-foreground">{RELATIONS[relation].heading}</dt>
                    {documents.map(({ id, document: other, can_remove }) => (
                        <dd key={id} className="mt-1.5 flex items-start justify-between gap-2">
                            <div className="min-w-0">
                                <Link href={`/documents/${other.id}`} className="font-medium break-words text-primary underline-offset-4 hover:underline">{other.title}</Link>
                                <p className="text-xs break-words text-muted-foreground">{aboutDocument(other)}</p>
                            </div>
                            {can_remove && (
                                <Button variant="ghost" size="sm" className="-mt-1.5 -mr-2 shrink-0" disabled={removing !== null} aria-label={`Remove, ${RELATIONS[relation].heading.toLowerCase()} ${other.title}`} onClick={() => remove(id)}>
                                    {removing === id ? 'Removing…' : 'Remove'}
                                </Button>
                            )}
                        </dd>
                    ))}
                </div>
            ))}
        </dl>
    );
}

export function RelateForm({ document, onClose }: { document: string; onClose: () => void }) {
    const form = useForm<{ relation: Relation; other: string }>({ relation: 'amends', other: '' });
    const first = useRef<HTMLButtonElement>(null);

    useEffect(() => first.current?.focus(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/documents/${document}/related`, { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <div className="grid gap-1.5">
                <Label htmlFor="relation">This Document</Label>
                <Select value={form.data.relation} onValueChange={(relation) => form.setData('relation', relation as Relation)}>
                    <SelectTrigger id="relation" ref={first} className="w-full" aria-invalid={!!form.errors.relation || undefined}><SelectValue /></SelectTrigger>
                    <SelectContent>
                        {Object.entries(RELATIONS).map(([relation, { choice }]) => <SelectItem key={relation} value={relation}>{choice}</SelectItem>)}
                    </SelectContent>
                </Select>
                <FieldError message={form.errors.relation} />
            </div>
            <DocumentPicker document={document} chosen={form.data.other} error={form.errors.other} onChoose={(other) => form.setData('other', other)} />
            <FormButtons busy={form.processing} disabled={form.data.other === ''} submitLabel="Add" busyLabel="Adding…" onClose={onClose} />
        </form>
    );
}

type Found = { text: string; documents: KnownDocument[] } | { text: string; problem: true };

/** Typing part of a title or reference lists the Documents to choose from. */
function DocumentPicker({ document, chosen, error, onChoose }: { document: string; chosen: string; error: string | undefined; onChoose: (id: string) => void }) {
    const id = useId();
    const [text, setText] = useState('');
    const [found, setFound] = useState<Found | null>(null);
    const wanted = text.trim();

    useEffect(() => {
        if (wanted === '') return undefined;
        const looking = new AbortController();
        // Not at every letter.
        const wait = setTimeout(() => {
            findDocuments(document, wanted, looking.signal)
                .then((documents) => setFound({ text: wanted, documents }))
                .catch(() => {
                    if (!looking.signal.aborted) setFound({ text: wanted, problem: true });
                });
        }, 250);
        return () => {
            clearTimeout(wait);
            looking.abort();
        };
    }, [document, wanted]);

    const documents = wanted !== '' && found && 'documents' in found ? found.documents : [];
    const said = wanted === '' ? 'Type part of its title or reference.'
        : found?.text !== wanted ? 'Looking…'
        : 'problem' in found ? 'The list could not be loaded. Type again to retry.'
        : found.documents.length === 0 ? 'No Document you can open has this in its title or reference.'
        : found.documents.length === 20 ? 'The first 20 are shown. Type more to narrow them down.'
        : found.documents.length === 1 ? '1 Document found.' : `${found.documents.length} Documents found.`;

    return (
        <div className="grid gap-1.5">
            <Label htmlFor={`${id}-text`}>The other Document</Label>
            <Input id={`${id}-text`} autoComplete="off" maxLength={200} value={text} aria-invalid={!!error || undefined} aria-describedby={`${id}-said`}
                onChange={(e) => {
                    setText(e.target.value);
                    // What was chosen may no longer be on the list.
                    onChoose('');
                }}
                onKeyDown={(e) => {
                    // Enter looks, and never sends the form half filled.
                    if (e.key === 'Enter') e.preventDefault();
                }} />
            <div id={`${id}-said`} aria-live="polite">
                {error ? <FieldError message={error} /> : <p className="text-xs text-muted-foreground">{said}</p>}
            </div>
            {documents.length > 0 && (
                <fieldset className="mt-1 max-h-72 overflow-y-auto rounded-md border">
                    <legend className="sr-only">Documents found</legend>
                    <div className="divide-y">
                        {documents.map((one) => (
                            <div key={one.id} className="flex items-start gap-3 px-3 text-sm hover:bg-accent has-checked:bg-accent">
                                <input id={`${id}-${one.id}`} type="radio" name={`${id}-other`} value={one.id} checked={chosen === one.id} onChange={() => onChoose(one.id)} className="mt-3.5 size-4 shrink-0 accent-primary" />
                                <label htmlFor={`${id}-${one.id}`} className="min-w-0 flex-1 cursor-pointer py-2.5">
                                    <span className="block font-medium break-words">{one.title}</span>
                                    <span className="block text-xs break-words text-muted-foreground">{aboutDocument(one)}</span>
                                </label>
                            </div>
                        ))}
                    </div>
                </fieldset>
            )}
        </div>
    );
}
