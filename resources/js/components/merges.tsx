// Merging duplicates (W14.13, D-225), on the page of the Contact or Project
// that is kept: the form that names the duplicate, and the panel that says
// what was merged into it, what is recorded of each, and undoes it.
import { router, useForm } from '@inertiajs/react';
import { type FormEvent, useId, useRef, useState } from 'react';
import { ContactPicker } from '@/components/contact-picker';
import { FieldError } from '@/components/field-error';
import { Field } from '@/components/form-field';
import { InPlace } from '@/components/in-place';
import { useProjectWord } from '@/components/project-parts';
import { RecordPicker } from '@/components/record-picker';
import { Button } from '@/components/ui/button';
import { FormButtons } from '@/components/version-actions';
import { formatDate } from '@/lib/format';
import { type FoundProject, projectChoices } from '@/lib/links';
import type { MergedRecord } from '@/lib/merges';

type Kept = { to: 'contact' | 'project'; id: string; name: string };

const page = ({ to, id }: Kept) => `/${to}s/${id}`;

export function MergeForm({ kept, onClose }: { kept: Kept; onClose: () => void }) {
    const id = useId();
    const { one, many } = useProjectWord();
    const form = useForm({ duplicate: '' });
    const element = useRef<HTMLFormElement>(null);
    const error = form.errors.duplicate;
    const contact = kept.to === 'contact';
    const word = contact ? 'Contact' : one;

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`${page(kept)}/merge`, { preserveScroll: true, onSuccess: onClose, onError: () => element.current?.querySelector('input')?.focus() });
    }

    return (
        <InPlace as="h2" title={`Merge a duplicate into “${kept.name}”`} onClose={onClose}
            hint={`The duplicate leaves the list, and its Documents${contact ? `, ${many}` : ''} and Facts are shown here. What is recorded of it, such as its ${contact ? 'TIN and address' : 'code and dates'}, is not copied: you can read it on this page. You can undo a merge at any time.`}>
            <form ref={element} onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
                <Field id={`${id}-duplicate`} label={`The duplicate ${word}`} error={error}>
                    {contact
                        ? <ContactPicker id={`${id}-duplicate`} contact="" name="" error={error} onChange={(chosen) => form.setData('duplicate', chosen)} none="No Contact has this in its name." />
                        : <RecordPicker<FoundProject> id={`${id}-duplicate`} chosen="" name="" error={error} from="/projects/find" offer={projectChoices} onChange={(chosen) => form.setData('duplicate', chosen)}
                            none="None has this in its name or code." failed="They could not be looked up. Check your connection and type again." />}
                </Field>
                <FormButtons busy={form.processing} submitLabel="Merge" busyLabel="Merging…" onClose={onClose} />
            </form>
        </InPlace>
    );
}

/** What was merged into it; nothing when nothing was. What was undone is gone from it, with its button: `onUndone` says where the focus goes. */
export function MergedPanel({ kept, merged, canUndo, onUndone }: { kept: Kept; merged: MergedRecord[]; canUndo: boolean; onUndone: () => void }) {
    if (merged.length === 0) return null;
    return (
        <section aria-labelledby="merged-title" className="min-w-0 rounded-lg border bg-card p-5">
            <h2 id="merged-title" className="text-base font-semibold">Merged duplicates</h2>
            <ul className="mt-3 divide-y border-t">
                {merged.map((one) => <MergedItem key={one.id} kept={kept} merged={one} canUndo={canUndo} onUndone={onUndone} />)}
            </ul>
        </section>
    );
}

function MergedItem({ kept, merged, canUndo, onUndone }: { kept: Kept; merged: MergedRecord; canUndo: boolean; onUndone: () => void }) {
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);

    function undo() {
        setError(null);
        router.post(`${page(kept)}/merged/${merged.id}/undo`, {}, {
            preserveScroll: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onSuccess: onUndone,
            onError: (errors) => setError(errors.merged ?? 'It could not be undone. Reload the page and try again.'),
        });
    }

    return (
        <li className="py-3 text-sm last:pb-0">
            <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
                <div className="min-w-0">
                    <p className="font-medium break-words">{merged.name}</p>
                    <p className="text-xs text-muted-foreground">Merged{merged.by && ` by ${merged.by}`}, {formatDate(merged.at)}</p>
                </div>
                {canUndo && <Button variant="outline" size="sm" disabled={busy} aria-label={`Undo the merge of ${merged.name}`} onClick={undo}>{busy ? 'Undoing…' : 'Undo'}</Button>}
            </div>
            {error && <div className="mt-2"><FieldError message={error} /></div>}
            {merged.details.length > 0 && (
                <dl className="mt-2 grid gap-1 text-xs">
                    {merged.details.map(({ label, value }) => (
                        <div key={label} className="flex flex-wrap gap-x-1.5">
                            <dt className="text-muted-foreground">{label}:</dt>
                            <dd className="min-w-0 break-words whitespace-pre-line tabular-nums">{value}</dd>
                        </div>
                    ))}
                </dl>
            )}
        </li>
    );
}
