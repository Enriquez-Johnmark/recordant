// Changing a filed Document from its page (W2.13, D-158): its details
// (Contribute, W2.5), and with Manage the Folder it is in (W2.7). Each opens
// in place under the title.
import { useForm } from '@inertiajs/react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { AmountInput } from '@/components/amount-input';
import { DateDetail } from '@/components/date-detail';
import { FieldError } from '@/components/field-error';
import { TypeFields } from '@/components/type-fields';
import { TypePicker } from '@/components/type-picker';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { FormButtons } from '@/components/version-actions';
import { type DocumentDetails, editable, formValues } from '@/lib/document-page';
import { SENSITIVITIES } from '@/lib/sensitivity';
import type { DocumentType, FolderChoice, Sensitivity } from '@/types';

/** "Nothing chosen" in a select, which cannot be blank there. */
const NONE = ' none';

export function DetailsForm({ document, types, onClose }: { document: DocumentDetails; types: DocumentType[]; onClose: () => void }) {
    // A save from an older page is refused (D-156). Starting again takes what
    // is there now, which the refusal brought along.
    const [attempt, setAttempt] = useState(0);
    return <DetailsFields key={attempt} document={document} types={types} onClose={onClose} onStartAgain={() => setAttempt((now) => now + 1)} />;
}

function DetailsFields({ document, types, onClose, onStartAgain }: { document: DocumentDetails; types: DocumentType[]; onClose: () => void; onStartAgain: () => void }) {
    // What the form was opened with, even when a refusal brings newer values.
    const [opened] = useState(document);
    const { standard } = opened;
    const form = useForm({
        revision: opened.revision,
        title: opened.title,
        document_type: opened.type_id,
        reference: standard.reference ?? '',
        document_date: standard.document_date ?? '',
        amount: standard.amount?.amount ?? '',
        currency: standard.amount?.currency ?? 'PHP',
        expiry_date: standard.expiry_date ?? '',
        event_date: standard.event_date ?? '',
        review_date: standard.review_date ?? '',
        sensitivity: standard.sensitivity ?? ('' as Sensitivity | ''),
        paper_original: standard.paper.original ?? ('' as '' | 'kept' | 'none'),
        paper_location: standard.paper.location ?? '',
        paper_keeper: standard.paper.keeper ?? '',
        ...formValues(opened.fields),
    });
    const title = useRef<HTMLInputElement>(null);
    // Errors on a type field come back as "details.<field id>".
    const errors = form.errors as Record<string, string | undefined>;
    const chosen = types.find((type) => type.id === form.data.document_type) ?? null;
    const sameType = form.data.document_type === opened.type_id;
    const fields = sameType ? editable(opened.fields) : (chosen?.fields ?? []);
    const drops = !sameType && opened.fields.some((field) => field.value !== null);

    useEffect(() => title.current?.focus(), []);

    // Another type has other fields; going back to its own brings its values back.
    function chooseType(id: string) {
        const values = id === opened.type_id ? formValues(opened.fields) : { details: {}, currencies: {} };
        form.setData((data) => (data.document_type === id ? data : { ...data, document_type: id, ...values }));
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        // A place typed before "We don't have one" goes with the answer.
        form.transform((data) => (data.paper_original === 'kept' ? data : { ...data, paper_location: '', paper_keeper: '' }));
        form.post(`/documents/${opened.document}/details`, { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-5">
            <div className="grid gap-5 lg:grid-cols-2">
                <div className="grid content-start gap-4">
                    <div className="grid gap-2">
                        <Label htmlFor="edit-title">Title</Label>
                        <Input id="edit-title" ref={title} maxLength={255} value={form.data.title} aria-invalid={!!errors.title || undefined} onChange={(e) => form.setData('title', e.target.value)} />
                        <FieldError message={errors.title} />
                    </div>
                    <div className="grid grid-cols-2 gap-3">
                        <div className="space-y-2">
                            <Label htmlFor="edit-reference">Reference no.</Label>
                            <Input id="edit-reference" maxLength={255} value={form.data.reference} aria-invalid={!!errors.reference || undefined} onChange={(e) => form.setData('reference', e.target.value)} />
                            <FieldError message={errors.reference} />
                        </div>
                        <DateDetail id="edit-document-date" label="Document date" value={form.data.document_date} error={errors.document_date} onChange={(v) => form.setData('document_date', v)} />
                        <div className="col-span-2 space-y-2">
                            <Label htmlFor="edit-amount">Amount</Label>
                            <AmountInput id="edit-amount" label="Amount" value={form.data.amount} currency={form.data.currency} invalid={!!(errors.amount || errors.currency)}
                                onValue={(v) => form.setData('amount', v)} onCurrency={(v) => form.setData('currency', v)} />
                            <FieldError message={errors.amount ?? errors.currency} />
                        </div>
                        <DateDetail id="edit-expiry-date" label="Expiry date" value={form.data.expiry_date} error={errors.expiry_date} onChange={(v) => form.setData('expiry_date', v)} />
                        <DateDetail id="edit-event-date" label="Event date" value={form.data.event_date} error={errors.event_date} onChange={(v) => form.setData('event_date', v)} />
                        <DateDetail id="edit-review-date" label="Review date" hint="The day to look at it again. You are reminded then." value={form.data.review_date} error={errors.review_date} onChange={(v) => form.setData('review_date', v)} />
                    </div>
                    <div className="grid gap-2">
                        <Label htmlFor="edit-sensitivity">Sensitivity</Label>
                        <Select value={form.data.sensitivity || NONE} onValueChange={(v) => form.setData('sensitivity', v === NONE ? '' : (v as Sensitivity))}>
                            <SelectTrigger id="edit-sensitivity" className="w-full" aria-describedby="edit-sensitivity-hint" aria-invalid={!!errors.sensitivity || undefined}><SelectValue /></SelectTrigger>
                            <SelectContent>
                                <SelectItem value={NONE}>No label</SelectItem>
                                {SENSITIVITIES.map((s) => <SelectItem key={s.value} value={s.value}>{s.label}</SelectItem>)}
                            </SelectContent>
                        </Select>
                        <div id="edit-sensitivity-hint">
                            {errors.sensitivity ? <FieldError message={errors.sensitivity} /> : <p className="text-xs text-muted-foreground">A label only. The Folder decides who can open it.</p>}
                        </div>
                    </div>
                </div>

                <div className="grid content-start gap-4">
                    <div className="space-y-2">
                        <Label htmlFor="edit-type">Document type</Label>
                        <TypePicker id="edit-type" types={types} value={form.data.document_type} onChange={chooseType} invalid={!!errors.document_type} />
                        <FieldError message={errors.document_type} />
                        {drops && <p className="text-xs text-warn">What was recorded in {opened.type_name}’s own fields is removed when you save. The Activity log keeps it.</p>}
                    </div>
                    {fields.length > 0 && (
                        <fieldset className="space-y-3 rounded-md border p-3">
                            <legend className="px-1 text-xs font-medium text-muted-foreground">{sameType ? opened.type_name : chosen?.name}, all optional</legend>
                            <TypeFields
                                fields={fields}
                                details={form.data.details}
                                currencies={form.data.currencies}
                                errors={errors}
                                onDetail={(id, value) => form.setData('details', { ...form.data.details, [id]: value })}
                                onCurrency={(id, value) => form.setData('currencies', { ...form.data.currencies, [id]: value })}
                            />
                            <FieldError message={errors.details} />
                        </fieldset>
                    )}
                    <div className="space-y-2">
                        <Label id="edit-paper">Do you have the paper?</Label>
                        <ToggleGroup type="single" variant="outline" className="flex-wrap" aria-labelledby="edit-paper" value={form.data.paper_original || NONE}
                            onValueChange={(v) => v && form.setData('paper_original', v === NONE ? '' : (v as 'kept' | 'none'))}>
                            <ToggleGroupItem value={NONE} className="px-4">Not recorded</ToggleGroupItem>
                            <ToggleGroupItem value="kept" className="px-4">We keep it</ToggleGroupItem>
                            <ToggleGroupItem value="none" className="px-4">We don’t have one</ToggleGroupItem>
                        </ToggleGroup>
                        <FieldError message={errors.paper_original} />
                    </div>
                    {form.data.paper_original === 'kept' && (
                        <div className="grid gap-3 sm:grid-cols-2">
                            <div className="space-y-2">
                                <Label htmlFor="edit-paper-location">Where it is</Label>
                                <Input id="edit-paper-location" maxLength={255} value={form.data.paper_location} aria-invalid={!!errors.paper_location || undefined} onChange={(e) => form.setData('paper_location', e.target.value)} />
                                <FieldError message={errors.paper_location} />
                            </div>
                            <div className="space-y-2">
                                <Label htmlFor="edit-paper-keeper">Who keeps it</Label>
                                <Input id="edit-paper-keeper" maxLength={255} value={form.data.paper_keeper} aria-invalid={!!errors.paper_keeper || undefined} onChange={(e) => form.setData('paper_keeper', e.target.value)} />
                                <FieldError message={errors.paper_keeper} />
                            </div>
                        </div>
                    )}
                </div>
            </div>

            {errors.revision && (
                <div role="alert" className="grid justify-items-start gap-2 rounded-md border border-warn/25 bg-warn-soft px-4 py-3 text-sm text-warn">
                    <p>Someone changed these details while you were editing, so nothing was saved.</p>
                    <Button type="button" variant="outline" size="sm" onClick={onStartAgain}>Start again from what is there now</Button>
                </div>
            )}
            <FormButtons busy={form.processing} disabled={!!errors.revision || form.data.title.trim() === '' || form.data.document_type === ''} submitLabel="Save details" busyLabel="Saving…" onClose={onClose} />
        </form>
    );
}

export function MoveForm({ document, targets, onClose }: { document: string; targets: FolderChoice[]; onClose: () => void }) {
    const form = useForm({ folder: '' });
    const first = useRef<HTMLButtonElement>(null);

    useEffect(() => first.current?.focus(), []);

    if (targets.length === 0) {
        return (
            <div className="grid justify-items-start gap-3">
                <p className="text-sm text-muted-foreground">There is no other Folder you can file into.</p>
                <Button ref={first} type="button" variant="ghost" onClick={onClose}>Close</Button>
            </div>
        );
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/documents/${document}/move`);
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <div className="grid gap-1.5">
                <Label htmlFor="move-to">Move into</Label>
                <Select value={form.data.folder} onValueChange={(folder) => form.setData('folder', folder)}>
                    <SelectTrigger ref={first} id="move-to" className="w-full" aria-invalid={!!form.errors.folder || undefined}><SelectValue placeholder="Choose a Folder" /></SelectTrigger>
                    <SelectContent>
                        {targets.map((target) => <SelectItem key={target.id} value={target.id}>{target.path}</SelectItem>)}
                    </SelectContent>
                </Select>
                <FieldError message={form.errors.folder} />
            </div>
            <FormButtons busy={form.processing} disabled={form.data.folder === ''} submitLabel="Move Document" busyLabel="Moving…" onClose={onClose} />
        </form>
    );
}
