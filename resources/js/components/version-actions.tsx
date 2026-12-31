// What a person may do to one Version, on its row of the Document page
// (W2.13, D-158): mark it Official or restore it, withdraw it, change its
// labels, move it to Trash. Each opens in place and returns to the page. The
// server says which a Version offers, and checks each again.
import { router, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { InPlace } from '@/components/in-place';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Textarea } from '@/components/ui/textarea';
import { markingHint, type VersionRow } from '@/lib/document-page';
import type { SharedProps } from '@/types';

export type VersionAction = 'approve' | 'reject' | 'ask' | 'stop-asking' | 'official' | 'withdraw' | 'labels' | 'read-again' | 'evidence' | 'trash';
/** The form open on the page: one of a Version's, or of the Document's. */
export type OpenForm = 'retention' | 'share' | 'details' | 'move' | 'trash-document' | 'related' | 'link' | 'fact' | `fact:${string}` | `proposal:${string}` | `${VersionAction}:${string}`;

/** "Nothing chosen" in a select, which cannot be blank there. */
const NONE = ' none';

type Props = {
    document: string;
    version: VersionRow;
    /** The number of the Official Version now, if there is one. */
    official: number | null;
    issueStatuses: string[];
    /** The page's main button marks this one, so its row repeats it only once it was approved. */
    main: boolean;
    open: OpenForm | null;
    onToggle: (form: OpenForm) => void;
    onClose: () => void;
};

export function VersionActions({ document, version, official, issueStatuses, main, open, onToggle, onClose }: Props) {
    const { can, number, id } = version;
    const { auth } = usePage<SharedProps>().props;
    const name = `v${number}`;
    // Whoever just gave the last approval looks here for what comes next.
    const approved = version.approval?.state === 'approved';
    const restores = version.state === 'superseded' || version.state === 'withdrawn';
    // The words on it come first, for someone who says them to press it.
    const button = (action: VersionAction, label: string) => (
        <Button key={action} variant="ghost" size="sm" className="first:-ml-3" aria-label={`${label}, ${name}`} aria-expanded={open === `${action}:${id}`} onClick={() => onToggle(`${action}:${id}`)}>
            {label}
        </Button>
    );
    const buttons = [
        can.approve && <Button key="approve" size="sm" className="mr-1" aria-label={`Approve ${name}`} aria-expanded={open === `approve:${id}`} onClick={() => onToggle(`approve:${id}`)}>Approve</Button>,
        can.approve && button('reject', 'Reject'),
        can.ask && button('ask', 'Ask for approval'),
        can.cancel && button('stop-asking', 'Stop asking'),
        can.mark_unapproved && button('official', restores ? 'Restore without approval' : 'Mark Official without approval'),
        can.mark && !can.mark_unapproved && (!main || approved) && (restores ? button('official', 'Restore as Official') : button('official', 'Mark Official')),
        can.withdraw && button('withdraw', 'Withdraw'),
        can.label && button('labels', 'Edit labels'),
        can.read_again && button('read-again', 'Read text again'),
        can.evidence && version.file.checked?.sound !== false && !version.file.virus && auth.can.download && auth.can.export && button('evidence', 'Evidence pack'),
        can.trash && button('trash', 'Move to Trash'),
    ].filter(Boolean);

    return (
        <>
            {buttons.length > 0 && <div className="mt-2 flex flex-wrap gap-1">{buttons}</div>}
            {open === `approve:${id}` && (
                <InPlace as="h4" title={`Approve ${name}?`} hint={version.approval && version.approval.steps.filter((step) => !step.by).length > 1 ? 'The next step is asked after you.' : 'Yours is the last step. Someone who manages the Folder then marks it Official.'} onClose={onClose}>
                    <Confirm url={`/versions/${id}/approval/approve`} problemKey="version" label={`Approve ${name}`} busyLabel="Approving…" cancelLabel="Cancel" failed="It could not be approved. Try again." onClose={onClose} />
                </InPlace>
            )}
            {open === `reject:${id}` && (
                <InPlace as="h4" title={`Reject ${name}`} hint="This ends its approval. Asking again starts from the first step." onClose={onClose}>
                    <NoteForm url={`/versions/${id}/approval/reject`} withReason withNote={false} submitLabel={`Reject ${name}`} busyLabel="Rejecting…" onClose={onClose} />
                </InPlace>
            )}
            {open === `ask:${id}` && (
                <InPlace as="h4" title={`Ask for approval of ${name}?`} hint="Whoever the first step names is told now, and the next ones in turn. You can’t approve what you ask for." onClose={onClose}>
                    <Confirm url={`/versions/${id}/approval`} problemKey="version" label="Ask for approval" busyLabel="Asking…" cancelLabel="Cancel" failed="It could not be asked for. Try again." onClose={onClose} />
                </InPlace>
            )}
            {open === `stop-asking:${id}` && (
                <InPlace as="h4" title={`Stop asking for approval of ${name}?`} hint="What was approved so far no longer counts." onClose={onClose}>
                    <Confirm url={`/versions/${id}/approval`} removes problemKey="version" label="Stop asking" busyLabel="Stopping…" cancelLabel="Keep asking" failed="It could not be stopped. Try again." onClose={onClose} />
                </InPlace>
            )}
            {open === `official:${id}` && can.mark_unapproved && (
                <InPlace as="h4" title={restores ? `Restore ${name} without approval` : `Mark ${name} Official without approval`} hint={`Only when it cannot wait: this Document type asks for approval first. The Version and the Activity log say that it was not approved. ${markingHint(version, official)}`} onClose={onClose}>
                    <NoteForm url={`/versions/${id}/official`} withReason withNote={false} submitLabel={restores ? 'Restore as Official' : 'Mark Official'} busyLabel="Saving…" onClose={onClose} />
                </InPlace>
            )}
            {open === `official:${id}` && !can.mark_unapproved && (
                <InPlace as="h4" title={restores ? `Restore ${name} as Official` : `Mark ${name} Official`} hint={markingHint(version, official)} onClose={onClose}>
                    <NoteForm url={`/versions/${id}/official`} submitLabel={restores ? 'Restore as Official' : 'Mark Official'} busyLabel="Saving…" onClose={onClose} />
                </InPlace>
            )}
            {open === `withdraw:${id}` && (
                <InPlace as="h4" title={`Withdraw ${name}`} hint="The Document then has no Official Version, and people with View see none. You can restore it later." onClose={onClose}>
                    <NoteForm url={`/versions/${id}/withdraw`} withReason submitLabel={`Withdraw ${name}`} busyLabel="Withdrawing…" onClose={onClose} />
                </InPlace>
            )}
            {open === `labels:${id}` && (
                <InPlace as="h4" title={`Labels of ${name}`} hint="They describe the paper, and do not change whether it is Official." onClose={onClose}>
                    <LabelsForm version={version} issueStatuses={issueStatuses} onClose={onClose} />
                </InPlace>
            )}
            {open === `read-again:${id}` && (
                <InPlace as="h4" title={`Read the text of ${name} again?`} hint="For when search misses words that are on the page. The file itself does not change, and what was read before stays until it is done." onClose={onClose}>
                    <Confirm url={`/versions/${id}/read-again`} problemKey="version" label="Read again" busyLabel="Asking…" cancelLabel="Cancel" failed="It could not be asked for. Try again." onClose={onClose} />
                </InPlace>
            )}
            {open === `evidence:${id}` && (
                <InPlace as="h4" title={`Evidence pack of ${name}`} hint="One ZIP file for your lawyer: the original file with its fingerprint (SHA-256), every check of it, the Activity log of this Document, how Recordant keeps files, and a draft affidavit to finish. The log says who opened the file and from where." onClose={onClose}>
                    <EvidencePack address={`/documents/${document}/versions/${number}/evidence-pack`} onClose={onClose} />
                </InPlace>
            )}
            {open === `trash:${id}` && (
                <InPlace as="h4" title={`Move ${name} to Trash?`} hint="The Document and its other Versions stay. You can restore it from Trash." onClose={onClose}>
                    <ConfirmTrash url={`/versions/${id}/trash`} problemKey="version" onClose={onClose} />
                </InPlace>
            )}
        </>
    );
}

/** Their password first, and then the browser saves what comes. */
function EvidencePack({ address, onClose }: { address: string; onClose: () => void }) {
    const reentry = useReentry();
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const confirm = useRef<HTMLButtonElement>(null);

    useEffect(() => confirm.current?.focus(), []);

    function make() {
        setProblem(null);
        router.post(address, {}, {
            preserveScroll: true,
            preserveState: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onSuccess: () => {
                window.location.assign(`${address}/download`);
                onClose();
            },
            onError: (errors) => {
                if (!reentry.askIfNeeded(errors, make)) setProblem('It could not be made. Try again.');
            },
        });
    }

    return (
        <div className="grid gap-3">
            <p className="max-w-prose text-sm text-muted-foreground">What it is worth as evidence is for the court to decide. Making it is recorded in the Activity log.</p>
            <FieldError message={problem ?? undefined} />
            <div className="flex flex-wrap gap-2">
                <Button ref={confirm} disabled={busy} onClick={make}>{busy ? 'Making…' : 'Download evidence pack'}</Button>
                <Button variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button>
            </div>
            {reentry.dialog}
        </div>
    );
}

export function FormButtons({ busy, disabled = false, submitLabel, busyLabel, onClose }: { busy: boolean; disabled?: boolean; submitLabel: string; busyLabel: string; onClose: () => void }) {
    return (
        <div className="flex flex-wrap gap-2">
            <Button type="submit" disabled={busy || disabled}>{busy ? busyLabel : submitLabel}</Button>
            <Button type="button" variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button>
        </div>
    );
}

function Words({ id, label, hint, value, error, required = false, first = false, onChange }: { id: string; label: string; hint: string; value: string; error: string | undefined; required?: boolean; /** Focus starts here. */ first?: boolean; onChange: (value: string) => void }) {
    const input = useRef<HTMLTextAreaElement>(null);
    useEffect(() => {
        if (first) input.current?.focus();
    }, [first]);

    return (
        <div className="grid gap-1.5">
            <Label htmlFor={id}>{label}</Label>
            <Textarea id={id} ref={input} rows={2} maxLength={1000} required={required} value={value} aria-invalid={!!error || undefined} aria-describedby={`${id}-hint`} onChange={(e) => onChange(e.target.value)} />
            <div id={`${id}-hint`}>{error ? <FieldError message={error} /> : <p className="text-xs text-muted-foreground">{hint}</p>}</div>
        </div>
    );
}

function NoteForm({ url, withReason = false, withNote = true, submitLabel, busyLabel, onClose }: { url: string; withReason?: boolean; withNote?: boolean; submitLabel: string; busyLabel: string; onClose: () => void }) {
    const form = useForm({ reason: '', note: '' });
    // What the rules refuse comes back about the Version itself.
    const errors = form.errors as Record<string, string | undefined>;

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform(({ reason, note }) => (withReason ? { reason, note } : { note }));
        form.post(url, { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            {withReason && <Words id="version-reason" label="Reason" hint="Shown to those who contribute, and kept in the Activity log." required first value={form.data.reason} error={errors.reason} onChange={(reason) => form.setData('reason', reason)} />}
            {withNote && <Words id="version-note" label="Note (optional)" hint="Such as who approved it." first={!withReason} value={form.data.note} error={errors.note} onChange={(note) => form.setData('note', note)} />}
            <FieldError message={errors.version} />
            <FormButtons busy={form.processing} disabled={withReason && form.data.reason.trim() === ''} submitLabel={submitLabel} busyLabel={busyLabel} onClose={onClose} />
        </form>
    );
}

function LabelsForm({ version, issueStatuses, onClose }: { version: VersionRow; issueStatuses: string[]; onClose: () => void }) {
    const { labels } = version;
    const form = useForm({ revision_label: labels.revision_label ?? '', issue_status: labels.issue_status ?? '' });
    const input = useRef<HTMLInputElement>(null);
    // One the Version has may stay though the type no longer has it (D-157).
    const statuses = labels.issue_status && !issueStatuses.includes(labels.issue_status) ? [...issueStatuses, labels.issue_status] : issueStatuses;

    useEffect(() => input.current?.focus(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/versions/${version.id}/labels`, { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <div className="grid gap-1.5">
                <Label htmlFor="version-revision">Revision label</Label>
                <Input id="version-revision" ref={input} autoComplete="off" maxLength={50} value={form.data.revision_label} aria-invalid={!!form.errors.revision_label || undefined} aria-describedby="version-revision-hint" onChange={(e) => form.setData('revision_label', e.target.value)} />
                <div id="version-revision-hint">
                    {form.errors.revision_label ? <FieldError message={form.errors.revision_label} /> : <p className="text-xs text-muted-foreground">If the paper has one, such as Rev 2.</p>}
                </div>
            </div>
            {statuses.length > 0 && (
                <div className="grid gap-1.5">
                    <Label htmlFor="version-status">Issue status</Label>
                    <Select value={form.data.issue_status || NONE} onValueChange={(v) => form.setData('issue_status', v === NONE ? '' : v)}>
                        <SelectTrigger id="version-status" className="w-full" aria-invalid={!!form.errors.issue_status || undefined}><SelectValue /></SelectTrigger>
                        <SelectContent>
                            <SelectItem value={NONE}>Not recorded</SelectItem>
                            {statuses.map((status) => <SelectItem key={status} value={status}>{status}</SelectItem>)}
                        </SelectContent>
                    </Select>
                    <FieldError message={form.errors.issue_status} />
                </div>
            )}
            <FormButtons busy={form.processing} submitLabel="Save labels" busyLabel="Saving…" onClose={onClose} />
        </form>
    );
}

/** The last step before something goes to Trash; it can come back. */
export function ConfirmTrash({ url, problemKey, onClose }: { url: string; problemKey: string; onClose: () => void }): ReactNode {
    return <Confirm url={url} problemKey={problemKey} label="Move to Trash" busyLabel="Moving…" cancelLabel="Keep it" failed="It could not be moved. Try again." onClose={onClose} />;
}

type Confirming = { url: string; /** Sent as a removal of what is at `url`. */ removes?: boolean; problemKey: string; label: string; busyLabel: string; cancelLabel: string; /** What is said when the server gave no reason. */ failed: string; onClose: () => void };

function Confirm({ url, removes = false, problemKey, label, busyLabel, cancelLabel, failed, onClose }: Confirming) {
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const confirm = useRef<HTMLButtonElement>(null);

    useEffect(() => confirm.current?.focus(), []);

    function send() {
        setProblem(null);
        router.visit(url, {
            method: removes ? 'delete' : 'post',
            preserveScroll: true,
            // A refusal is said here, so this stays open.
            preserveState: true,
            onStart: () => setBusy(true),
            onSuccess: onClose,
            onError: (errors) => setProblem(errors[problemKey] ?? failed),
            onFinish: () => setBusy(false),
        });
    }

    return (
        <div className="grid gap-3">
            <FieldError message={problem ?? undefined} />
            <div className="flex flex-wrap gap-2">
                <Button ref={confirm} disabled={busy} onClick={send}>{busy ? busyLabel : label}</Button>
                <Button variant="ghost" disabled={busy} onClick={onClose}>{cancelLabel}</Button>
            </div>
        </div>
    );
}
