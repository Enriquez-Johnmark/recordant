import { useForm } from '@inertiajs/react';
import { CheckCircle2, Fingerprint, ShieldQuestion, Signature, TriangleAlert } from 'lucide-react';
import { type FormEvent, useEffect, useState } from 'react';
import { AmountInput } from '@/components/amount-input';
import { DateDetail } from '@/components/date-detail';
import { FilingLinks } from '@/components/document-links';
import { FieldError } from '@/components/field-error';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Separator } from '@/components/ui/separator';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { useProjectWord } from '@/components/project-parts';
import { SplitNotice } from '@/components/split-scan';
import { SameFileNotice } from '@/components/same-file-notice';
import { ProposedDetails } from '@/components/proposed-details';
import { TakeOut } from '@/components/take-out';
import { TypeFields } from '@/components/type-fields';
import { TypePicker } from '@/components/type-picker';
import { codeOn } from '@/lib/findings';
import { formatSize } from '@/lib/format';
import { type ChosenLink, type LinkType, MOST_WHILE_FILING } from '@/lib/links';
import type { Reading } from '@/lib/proposals';
import { signatureSaid } from '@/lib/signatures';
import { uncheckedLine } from '@/lib/unchecked';
import { virusInside } from '@/lib/unlocking';
import { placeForLabel, placeForType, SENSITIVITIES, sensitivityLabel } from '@/lib/sensitivity';
import type { DocumentType, FolderChoice, InboxItem, Sensitivity, SuggestedFolders } from '@/types';

/** "Nothing chosen" in a select, which cannot be blank there. No issue status starts with a space. */
const NONE = ' none';

function Step({ n, title, children }: { n: number; title: string; children: React.ReactNode }) {
    return (
        <section className="space-y-3">
            <h3 className="flex items-center gap-2 text-sm font-semibold">
                <span className="flex size-5 items-center justify-center rounded-full bg-primary text-[11px] text-primary-foreground">{n}</span>
                {title}
            </h3>
            {children}
        </section>
    );
}

// Rendered with key={item.id}, so each item starts with a fresh form.
export function FilingPanel({ item, types, linkTypes, folders, suggested, reading, onSplit }: { item: InboxItem; /** What AI read of it; none where there is no AI. */ reading: Reading | null; types: DocumentType[]; linkTypes: LinkType[]; folders: FolderChoice[]; suggested: SuggestedFolders; onSplit: () => void }) {
    const { many } = useProjectWord();
    const titleFromName = item.filename.replace(/\.[^.]+$/, '').replace(/[_-]+/g, ' ');
    // What someone outside was asked for starts the form (W12.2, D-250).
    const asked = types.find(({ id }) => id === item.answers?.type_id) ?? null;
    const form = useForm({
        document_type: asked?.id ?? '',
        file_as: asked?.default_file_as ?? 'official' as 'official' | 'draft',
        title: titleFromName,
        reference: item.found.reference?.number ?? '',
        document_date: '',
        amount: '',
        currency: 'PHP',
        expiry_date: '',
        event_date: '',
        folder: '',
        revision_label: '',
        issue_status: '',
        sensitivity: '' as Sensitivity | '',
        paper_original: '' as '' | 'kept' | 'none',
        paper_location: '',
        paper_keeper: '',
        details: {} as Record<string, string>,
        currencies: {} as Record<string, string>,
        links: (item.answers?.record ? [{ to: item.answers.to, id: item.answers.record, link_type: '' }] : []) as ChosenLink[],
    });
    // What the person chose themselves, which nothing changes for them (D-157).
    const [byHand, setByHand] = useState({ sensitivity: false, folder: false });
    // The number in a code (W14.5, D-218), which may come after the form is
    // open: it takes an empty field nobody touched, and nothing else.
    const { reference } = item.found;
    const [typedReference, setTypedReference] = useState(false);
    const { setData } = form;
    const number = reference?.number;
    useEffect(() => {
        if (number !== undefined && !typedReference) setData('reference', number);
    }, [number, typedReference, setData]);
    const contact = reading?.contact ?? null;
    const names = { ...(item.answers?.record && { [item.answers.record]: item.answers.name ?? '' }), ...(contact && { [contact.id]: contact.name }) };
    const fromCode = reference !== null && form.data.reference === reference.number;
    const chosen = types.find((t) => t.id === form.data.document_type) ?? null;
    // Where the type keeps the supplier's TIN, as on an invoice (W14.2).
    const tinField = chosen?.fields.find((field) => field.preset_key === 'supplier_tin');
    const label = form.data.sensitivity;
    const isSuggested = !byHand.folder && label !== '' && form.data.folder !== '' && suggested[label] === form.data.folder;
    // Errors on a type field come back as "details.<field id>".
    const errors = form.errors as Record<string, string | undefined>;

    // A new type starts its fields afresh and brings its default (D-153).
    function chooseType(id: string) {
        const type = types.find((t) => t.id === id);
        form.setData((data) => ({
            ...data,
            ...placeForType(data, byHand, type ?? null, suggested),
            document_type: id,
            issue_status: '',
            file_as: type?.default_file_as ?? data.file_as,
            details: {},
            currencies: {},
        }));
    }

    function chooseLabel(sensitivity: Sensitivity | '') {
        setByHand((now) => ({ ...now, sensitivity: true }));
        form.setData((data) => ({ ...data, ...placeForLabel(data, byHand, sensitivity, suggested) }));
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        // A place typed before "We don't have one" goes with the answer.
        form.transform((data) => (data.paper_original === 'kept' ? data : { ...data, paper_location: '', paper_keeper: '' }));
        form.post(`/inbox/${item.document_id}/file`, { preserveScroll: true });
    }

    const signature = item.signature && signatureSaid(item.signature);

    return (
        <form onSubmit={submit} className="flex h-full min-w-0 flex-col" aria-label={`File ${item.filename}`}>
            <div className="space-y-1 border-b p-5">
                <h2 className="truncate font-semibold" title={item.filename}>{item.filename}</h2>
                <p className="text-xs text-muted-foreground">{formatSize(item.size_bytes)} · {item.mime_type}</p>
                <div className="flex flex-wrap gap-1.5 pt-1">
                    {item.virus ? <Badge variant="secondary" className="text-destructive"><TriangleAlert /> Virus found</Badge> : item.unchecked ? <Badge variant="secondary" className="text-warn"><ShieldQuestion /> {uncheckedLine(item.unchecked)}</Badge> : <Badge variant="secondary"><CheckCircle2 /> Checked</Badge>}
                    <Badge variant="secondary" title={item.sha256 ?? ''}><Fingerprint /> Fingerprint recorded</Badge>
                    {signature && <Badge variant="secondary" className={signature.careful ? 'text-warn' : ''}><Signature /> {signature.line}</Badge>}
                </div>
                {item.by_email && <p className="pt-1 text-sm break-words">It came by email from {item.by_email}.</p>}
                {item.virus && <p className="pt-1 text-sm text-destructive">{virusInside(item.virus, null)}</p>}
                {item.sent_through && <p className="pt-1 text-sm break-words">{item.sent_through}, who is outside the company, sent it through an upload link.</p>}
                {item.answers && <p className="pt-1 text-sm break-words">{item.answers.from}, who is outside the company, sent it in the client portal{item.answers.name && `, for ${item.answers.name}`}.</p>}
                {signature?.meaning && <p className="pt-1 text-sm text-muted-foreground">{signature.meaning}</p>}
            </div>

            {/* Positioned, so the selects' hidden inputs cannot stretch the page. */}
            <div className="relative flex-1 overflow-y-auto">
            <SameFileNotice item={item} />
            <SplitNotice item={item} onOpen={onSplit} />
            <div className="space-y-6 p-5">
                <Step n={1} title="What is it?">
                    <div className="space-y-2">
                        <Label htmlFor="document_type">Document type</Label>
                        <TypePicker id="document_type" types={types} value={form.data.document_type} onChange={chooseType} invalid={!!form.errors.document_type} />
                        <FieldError message={form.errors.document_type} />
                    </div>
                    <div className="space-y-2">
                        <Label>File as</Label>
                        <ToggleGroup type="single" variant="outline" value={chosen?.needs_approval ? 'draft' : form.data.file_as} disabled={chosen?.needs_approval}
                            onValueChange={(v) => v && form.setData('file_as', v as 'official' | 'draft')}>
                            <ToggleGroupItem value="official" className="px-4">Official record</ToggleGroupItem>
                            <ToggleGroupItem value="draft" className="px-4">Draft</ToggleGroupItem>
                        </ToggleGroup>
                        {chosen?.needs_approval && <p className="text-xs text-muted-foreground">“{chosen.name}” needs approval before it is Official, so it is filed as a Draft.</p>}
                    </div>
                    {/* This Version's own labels; they say nothing about Draft or Official (W2.6, D-157). */}
                    <div className="grid gap-3 sm:grid-cols-2">
                        <div className="space-y-2">
                            <Label htmlFor="revision_label">Revision label</Label>
                            <Input id="revision_label" autoComplete="off" maxLength={50} value={form.data.revision_label}
                                aria-invalid={!!form.errors.revision_label || undefined}
                                aria-describedby={form.errors.revision_label ? undefined : 'revision_label-hint'}
                                onChange={(e) => form.setData('revision_label', e.target.value)} />
                            {!form.errors.revision_label && <p id="revision_label-hint" className="text-xs text-muted-foreground">If the paper has one, such as Rev 2.</p>}
                            <FieldError message={form.errors.revision_label} />
                        </div>
                        {chosen && chosen.issue_statuses.length > 0 && (
                            <div className="space-y-2">
                                <Label htmlFor="issue_status">Issue status</Label>
                                <Select value={form.data.issue_status || NONE} onValueChange={(v) => form.setData('issue_status', v === NONE ? '' : v)}>
                                    <SelectTrigger id="issue_status" className="w-full" aria-invalid={!!form.errors.issue_status || undefined}><SelectValue /></SelectTrigger>
                                    <SelectContent>
                                        <SelectItem value={NONE}>Not recorded</SelectItem>
                                        {chosen.issue_statuses.map((status) => <SelectItem key={status} value={status}>{status}</SelectItem>)}
                                    </SelectContent>
                                </Select>
                                <FieldError message={form.errors.issue_status} />
                            </div>
                        )}
                    </div>
                </Step>
                <Separator />
                <Step n={2} title="Details">
                    {reading && item.document_id && (
                        <ProposedDetails
                            document={item.document_id}
                            reading={reading}
                            taken={{
                                document_date: form.data.document_date,
                                amount: { amount: form.data.amount, currency: form.data.currency },
                                reference: form.data.reference,
                                tin: tinField ? form.data.details[tinField.id] ?? '' : null,
                                linked: form.data.links.some(({ id }) => id === contact?.id),
                                can_link: form.data.links.length < MOST_WHILE_FILING,
                            }}
                            onDate={(day) => form.setData('document_date', day)}
                            onAmount={(money) => form.setData((data) => ({ ...data, ...money }))}
                            onReference={(value) => {
                                setTypedReference(true);
                                form.setData('reference', value);
                            }}
                            onTin={(value) => tinField && form.setData('details', { ...form.data.details, [tinField.id]: value })}
                            onContact={({ id }) => form.setData('links', [...form.data.links, { to: 'contact', id, link_type: '' }])}
                        />
                    )}
                    <div className="space-y-2">
                        <Label htmlFor="title">Title</Label>
                        <Input id="title" value={form.data.title} onChange={(e) => form.setData('title', e.target.value)} />
                        <FieldError message={form.errors.title} />
                    </div>
                    {/* The standard details, the same for every type and all optional (W2.5, D-156). */}
                    <div className="grid grid-cols-2 gap-3">
                        <div className="space-y-2">
                            <Label htmlFor="reference">Reference no.</Label>
                            <Input id="reference" value={form.data.reference} maxLength={255} aria-invalid={!!form.errors.reference || undefined} aria-describedby={fromCode ? 'reference-hint' : undefined}
                                onChange={(e) => {
                                    setTypedReference(true);
                                    form.setData('reference', e.target.value);
                                }} />
                            {fromCode && !form.errors.reference && <p id="reference-hint" className="text-xs text-muted-foreground">From {codeOn(reference)}. Check it.</p>}
                            <FieldError message={form.errors.reference} />
                        </div>
                        <DateDetail id="document_date" label="Document date" value={form.data.document_date} error={form.errors.document_date} onChange={(v) => form.setData('document_date', v)} />
                        <div className="col-span-2 space-y-2">
                            <Label htmlFor="amount">Amount</Label>
                            <AmountInput
                                id="amount"
                                label="Amount"
                                value={form.data.amount}
                                currency={form.data.currency}
                                invalid={!!(form.errors.amount || form.errors.currency)}
                                onValue={(v) => form.setData('amount', v)}
                                onCurrency={(v) => form.setData('currency', v)}
                            />
                            <FieldError message={form.errors.amount ?? form.errors.currency} />
                        </div>
                        <DateDetail id="expiry_date" label="Expiry date" hint={chosen?.usually_expires ? 'This type usually has one.' : undefined} value={form.data.expiry_date} error={form.errors.expiry_date} onChange={(v) => form.setData('expiry_date', v)} />
                        <DateDetail id="event_date" label="Event date" hint="Such as a hearing or meeting." value={form.data.event_date} error={form.errors.event_date} onChange={(v) => form.setData('event_date', v)} />
                    </div>
                    {chosen && chosen.fields.length > 0 && (
                        <fieldset className="space-y-3 rounded-md border p-3">
                            <legend className="px-1 text-xs font-medium text-muted-foreground">{chosen.name}, all optional</legend>
                            <TypeFields
                                fields={chosen.fields}
                                details={form.data.details}
                                currencies={form.data.currencies}
                                errors={errors}
                                onDetail={(id, value) => form.setData('details', { ...form.data.details, [id]: value })}
                                onCurrency={(id, value) => form.setData('currencies', { ...form.data.currencies, [id]: value })}
                            />
                            <FieldError message={errors.details} />
                        </fieldset>
                    )}
                </Step>
                <Separator />
                <Step n={3} title="Where it goes">
                    <div className="space-y-2">
                        <Label htmlFor="sensitivity">Sensitivity</Label>
                        <Select value={label || NONE} onValueChange={(v) => chooseLabel(v === NONE ? '' : (v as Sensitivity))}>
                            <SelectTrigger id="sensitivity" className="w-full" aria-describedby="sensitivity-hint" aria-invalid={!!form.errors.sensitivity || undefined}><SelectValue /></SelectTrigger>
                            <SelectContent>
                                <SelectItem value={NONE}>No label</SelectItem>
                                {SENSITIVITIES.map((s) => <SelectItem key={s.value} value={s.value}>{s.label}</SelectItem>)}
                            </SelectContent>
                        </Select>
                        {form.errors.sensitivity
                            ? <FieldError message={form.errors.sensitivity} />
                            : <p id="sensitivity-hint" className="text-xs text-muted-foreground">A label only. The Folder decides who can open it.</p>}
                    </div>
                    <div className="space-y-2">
                        <Label htmlFor="folder">Folder</Label>
                        {folders.length > 0 ? (
                            <Select value={form.data.folder} onValueChange={(v) => {
                                setByHand((now) => ({ ...now, folder: true }));
                                form.setData('folder', v);
                            }}>
                                <SelectTrigger id="folder" className="w-full" aria-describedby={isSuggested ? 'folder-hint' : undefined}><SelectValue placeholder="Choose a Folder" /></SelectTrigger>
                                <SelectContent>
                                    {folders.map((f) => <SelectItem key={f.id} value={f.id}>{f.path}</SelectItem>)}
                                </SelectContent>
                            </Select>
                        ) : (
                            <p id="folder" className="text-xs text-muted-foreground">
                                There is no Folder you can file into yet. Ask someone who manages a Folder to let you contribute to it.
                            </p>
                        )}
                        {isSuggested && !form.errors.folder && (
                            <p id="folder-hint" className="text-xs text-muted-foreground">Suggested for the label {sensitivityLabel(label)}. You can choose another.</p>
                        )}
                        <FieldError message={form.errors.folder} />
                    </div>
                </Step>
                <Separator />
                <Step n={4} title={`Contacts and ${many}`}>
                    {form.data.links.length === 0 && <p className="text-xs text-muted-foreground">Optional: who and what this Document is for.</p>}
                    <FilingLinks names={names} links={form.data.links} types={linkTypes} errors={errors} onChange={(links) => form.setData('links', links)} />
                </Step>
                <Separator />
                <Step n={5} title="Paper original">
                    <div className="space-y-2">
                        <Label id="paper_original">Do you have the paper?</Label>
                        <ToggleGroup type="single" variant="outline" className="flex-wrap" aria-labelledby="paper_original" value={form.data.paper_original || NONE}
                            onValueChange={(v) => v && form.setData('paper_original', v === NONE ? '' : (v as 'kept' | 'none'))}>
                            <ToggleGroupItem value={NONE} className="px-4">Not recorded</ToggleGroupItem>
                            <ToggleGroupItem value="kept" className="px-4">We keep it</ToggleGroupItem>
                            <ToggleGroupItem value="none" className="px-4">We don’t have one</ToggleGroupItem>
                        </ToggleGroup>
                        {chosen?.usually_on_paper && !form.errors.paper_original && (
                            <p className="text-xs text-muted-foreground">This type is usually kept on paper.</p>
                        )}
                        <FieldError message={form.errors.paper_original} />
                    </div>
                    {form.data.paper_original === 'kept' && (
                        <div className="grid gap-3 sm:grid-cols-2">
                            <div className="space-y-2">
                                <Label htmlFor="paper_location">Where it is</Label>
                                <Input id="paper_location" maxLength={255} placeholder="e.g. Cabinet B, drawer 2" value={form.data.paper_location}
                                    aria-invalid={!!form.errors.paper_location || undefined} onChange={(e) => form.setData('paper_location', e.target.value)} />
                                <FieldError message={form.errors.paper_location} />
                            </div>
                            <div className="space-y-2">
                                <Label htmlFor="paper_keeper">Who keeps it</Label>
                                <Input id="paper_keeper" maxLength={255} placeholder="e.g. Accounting" value={form.data.paper_keeper}
                                    aria-invalid={!!form.errors.paper_keeper || undefined} onChange={(e) => form.setData('paper_keeper', e.target.value)} />
                                <FieldError message={form.errors.paper_keeper} />
                            </div>
                        </div>
                    )}
                </Step>
            </div>
            </div>

            <TakeOut item={item}>
                <Button type="submit" disabled={form.processing}>File document</Button>
            </TakeOut>
        </form>
    );
}
