// The Document page (W2.13, D-158): what one filed Document is, its
// Versions, its details, where the paper is, who can open it and what
// happened to it. The server sends only what the person's level allows:
// someone with View gets the Official Version and no Activity, and nothing
// here may hint that there is more. What the person may change opens in
// place, one form at a time, and comes back here.
import { Head, Link, usePage } from '@inertiajs/react';
import { ArrowLeft, ChevronRight, CircleCheck, Link2, Signature as SignatureIcon, TriangleAlert } from 'lucide-react';
import { Fragment, type ReactNode, useCallback, useRef, useState } from 'react';
import { CopyNow } from '@/components/copy-now';
import { EntryPanel } from '@/components/entry-panel';
import { Facts } from '@/components/document-facts';
import { DocumentComments } from '@/components/document-comments';
import { DetailsForm, MoveForm } from '@/components/document-forms';
import { DocumentHolds } from '@/components/document-holds';
import { DocumentRetention } from '@/components/document-retention';
import { DocumentSharing } from '@/components/document-sharing';
import { LinkForm, LinkList } from '@/components/document-links';
import { UseReference } from '@/components/found-reference';
import { InPlace, useOneOpen } from '@/components/in-place';
import { LineItems } from '@/components/line-items';
import { OnTheWay, useNewVersion, VersionInput } from '@/components/new-version';
import { useProjectWord } from '@/components/project-parts';
import { RelatedList, RelateForm } from '@/components/related-documents';
import { StatusLabel } from '@/components/status-label';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { ConfirmTrash, type OpenForm, VersionActions } from '@/components/version-actions';
import { VersionFile } from '@/components/version-file';
import { VersionPreview } from '@/components/version-preview';
import { type Everyone, EveryoneList, WhyCanIOpen } from '@/components/who-can-open';
import CompanyLayout from '@/layouts/CompanyLayout';
import { captureSaid } from '@/lib/captures';
import { pagesSaid, readPages } from '@/lib/splitting';
import type { Comments } from '@/lib/comments';
import {
    type ActivityPanel,
    type Approval,
    approvalLine,
    approvalSteps,
    type Arriving,
    basedOn,
    type DocumentDetails,
    type InFolder,
    type OfficialVersion,
    paperLine,
    STATES,
    valueText,
    versionName,
    type VersionRow,
    type Versions,
    waitingDraft,
    whoName,
} from '@/lib/document-page';
import type { DocumentFacts } from '@/lib/facts';
import type { ProposedFacts } from '@/lib/fact-proposals';
import type { Found, FoundReference } from '@/lib/findings';
import { folderUrl, type Reason } from '@/lib/folders';
import { formatAmount, formatDate, formatDay } from '@/lib/format';
import type { DocumentHolds as Holds } from '@/lib/holds';
import type { DocumentRetention as Retention } from '@/lib/retention';
import type { DocumentLink, LinkType } from '@/lib/links';
import type { RelatedDocument } from '@/lib/related';
import { sensitivityLabel } from '@/lib/sensitivity';
import { signatureSaid } from '@/lib/signatures';
import type { Sharing } from '@/lib/sharing';
import type { DocumentType, FolderChoice, SharedProps, Signature } from '@/types';

type Props = {
    document: DocumentDetails;
    folder: InFolder;
    versions: Versions;
    /** Not there at all with View, like `activity`. */
    types?: DocumentType[];
    activity?: ActivityPanel;
    /** How long it is kept (W11.1). */
    retention: Retention;
    /** The legal holds it is on; for an admin alone (W11.2). */
    holds?: Holds;
    /** Its links for people outside, for whoever may know of them (W12.1). */
    sharing?: Sharing;
    /** The link that was just made: shown this once. */
    new_link?: string | null;
    /** What people said of it; from Contribute, as `types` (W10.6). */
    comments?: Comments;
    /** Only with Manage: where the Document can go. */
    targets?: FolderChoice[];
    why: Reason[];
    /** Only those the person can open (W9.2). */
    related: RelatedDocument[];
    /** The Contacts and Projects it is linked to (W6.3). */
    links: DocumentLink[];
    /** The types a new Link can have; from Contribute, as `types`. */
    link_types?: LinkType[];
    /** What it says of Contacts and Projects (W14.12). */
    facts: DocumentFacts;
    /** It has places to fill, and they may use it (W14.10). */
    template: boolean;
    /** The number in a code, from Contribute, and line items (W14.5). */
    found: Found;
    /** The Facts AI proposes, from Contribute (W14.15, D-263). */
    proposed?: ProposedFacts;
    /** Only with Manage. */
    everyone?: Everyone;
    /** Their own new Versions on the way; from Contribute, as `types`. */
    arriving?: Arriving[];
};

export default function Show({ document, folder, versions, types, activity, retention, holds, sharing, new_link: newLink, comments, targets, why, related, links, link_types, facts, proposed, template, found, everyone, arriving }: Props) {
    const { many } = useProjectWord();
    const heading = useRef<HTMLHeadingElement>(null);
    const { open, toggle, close } = useOneOpen<OpenForm>(useCallback(() => heading.current, []));
    const { input, sending, sent, send, choose, busy } = useNewVersion(document.document);
    const waiting = 'all' in versions ? waitingDraft(versions.all) : null;
    const { auth } = usePage<SharedProps>().props;
    const flash = usePage().flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;
    const official = 'all' in versions ? versions.all.find((version) => version.state === 'official') : versions.official;
    const { standard } = document;
    // What people rely on is shown first, and the newest where there is none.
    const [chosen, setChosen] = useState<number | null>(null);
    const previewHeading = useRef<HTMLHeadingElement>(null);
    const shown = 'all' in versions ? (versions.all.find((version) => version.number === chosen) ?? official ?? versions.all[0]) : official;
    /** The page of it that was asked for, and which time. */
    const [at, setAt] = useState({ page: 1, time: 0 });
    const show = (number: number, page = 1) => {
        setChosen(number);
        setAt(({ time }) => ({ page, time: page === 1 ? time : time + 1 }));
        // After the page has it: the preview may be far above.
        requestAnimationFrame(() => {
            previewHeading.current?.focus({ preventScroll: true });
            previewHeading.current?.scrollIntoView({ block: 'nearest' });
        });
    };

    return (
        <CompanyLayout>
            <Head title={document.title} />

            <nav aria-label="Folder" className="text-sm">
                <Link href={folderUrl(folder.id, 'documents')} className="inline-flex max-w-full flex-wrap items-center gap-x-1 rounded-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
                    <ArrowLeft className="size-3.5 shrink-0" aria-hidden />
                    <span className="sr-only">Back to </span>
                    {folder.path.split(' › ').map((name, depth) => (
                        // A path has each place once.
                        <Fragment key={`${depth} ${name}`}>
                            {depth > 0 && <ChevronRight className="size-3.5 shrink-0" aria-hidden />}
                            <span className="break-words">{name}</span>
                        </Fragment>
                    ))}
                </Link>
            </nav>

            <header className="mt-2 flex flex-wrap items-start justify-between gap-x-6 gap-y-4">
                <div className="min-w-0">
                    <h1 ref={heading} tabIndex={-1} className="text-2xl font-semibold tracking-tight break-words outline-none">{document.title}</h1>
                    <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-2 text-sm">
                        <span className="text-muted-foreground">{document.type_name}</span>
                        <StatusLabel tone={official ? 'ok' : 'neutral'}>{official ? `Official: v${official.number}` : 'No Official version'}</StatusLabel>
                        {document.expired && standard.expiry_date && <StatusLabel tone="warn">{`Expired ${formatDay(standard.expiry_date)}`}</StatusLabel>}
                    </div>
                </div>
                {(waiting || types || targets || template) && (
                    <div className="flex flex-wrap gap-2">
                        {waiting && (
                            <Button aria-expanded={open === `official:${waiting.id}`} onClick={() => toggle(`official:${waiting.id}`)}>Mark v{waiting.number} Official</Button>
                        )}
                        {arriving && (
                            <>
                                <Button variant={waiting ? 'outline' : 'default'} disabled={busy} onClick={choose}>Upload new version</Button>
                                <VersionInput input={input} onChoose={send} />
                            </>
                        )}
                        {template && <Button asChild variant="outline"><Link href={`/templates/${document.document}`}>Make a Document from it</Link></Button>}
                        {types && <Button variant="outline" aria-expanded={open === 'details'} onClick={() => toggle('details')}>Edit details</Button>}
                        {targets && <Button variant="outline" aria-expanded={open === 'move'} onClick={() => toggle('move')}>Move</Button>}
                        {targets && <Button variant="ghost" aria-expanded={open === 'trash-document'} onClick={() => toggle('trash-document')}>Move to Trash</Button>}
                    </div>
                )}
            </header>

            {open === 'details' && types && (
                <InPlace as="h2" title="Edit details" onClose={close}><DetailsForm document={document} types={types} onClose={close} /></InPlace>
            )}
            {open === 'move' && targets && (
                <InPlace as="h2" title="Move this Document" hint="Who can open it follows its Folder, so moving it can change that at once." onClose={close}>
                    <MoveForm document={document.document} targets={targets} onClose={close} />
                </InPlace>
            )}
            {open === 'trash-document' && targets && (
                <InPlace as="h2" title="Move this Document to Trash?" hint="All its Versions go with it, and nobody can open it from its Folder. Those who manage the Folder can restore it from Trash." onClose={close}>
                    <ConfirmTrash url={`/documents/${document.document}/trash`} problemKey="document" onClose={close} />
                </InPlace>
            )}

            <output aria-live="polite" className="block">
                {status && (
                    <p className="mt-6 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok">
                        <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden />
                        {status}
                    </p>
                )}
            </output>

            {newLink && <CopyNow key={newLink} secret={newLink} icon={Link2} title="Copy the link now" about="It is shown this once. Send it to whom it is for: whoever has it can open this Version. Tell them its password another way, if it has one." />}

            <div className="mt-8 grid items-start gap-6 lg:grid-cols-[minmax(0,1fr)_20rem] lg:grid-rows-[auto_auto_auto_1fr]">
                <div className="grid min-w-0 gap-6">
                {shown && <VersionPreview key={`${shown.number}:${at.time}`} start={at.page} pages={`/documents/${document.document}/versions/${shown.number}/pages`} reload="versions" canDownload={auth.can.download} name={versionName(shown.number, shown.labels)} file={shown.file} heading={previewHeading} />}
                {'all' in versions ? <AllVersions document={document.document} versions={versions.all} shown={shown?.number ?? null} onShow={(number) => show(number)} official={official?.number ?? null} onTheWay={arriving && <OnTheWay sending={sending} sent={sent} arriving={arriving} />}>{(version) => (
                    <VersionActions document={document.document} version={version} official={official?.number ?? null} issueStatuses={types?.find((type) => type.id === document.type_id)?.issue_statuses ?? []}
                        main={version.id === waiting?.id} open={open} onToggle={toggle} onClose={close} />
                )}</AllVersions> : <OnlyOfficial document={document.document} official={versions.official} />}
                </div>
                <div className="grid min-w-0 gap-6 lg:row-span-4">
                    <Details document={document} found={types ? found.reference : null} />
                    {(links.length > 0 || link_types) && (
                        <Panel id="links-title" title={`Contacts and ${many}`}>
                            {links.length > 0
                                ? <LinkList document={document.document} links={links} canRemove={link_types !== undefined} onRemoved={() => heading.current?.focus()} />
                                : <p className="mt-1 text-sm text-muted-foreground">Who and what this Document is for.</p>}
                            {link_types && <Button variant="outline" size="sm" className="mt-4" aria-expanded={open === 'link'} onClick={() => toggle('link')}>Add link</Button>}
                            {open === 'link' && link_types && (
                                <InPlace as="h3" title="Add a link" hint="A link changes nobody’s access. The Folder decides who can open the Document." onClose={close}>
                                    <LinkForm document={document.document} types={link_types} onClose={close} />
                                </InPlace>
                            )}
                        </Panel>
                    )}
                    {(facts.facts.length > 0 || types) && (
                        <Panel id="facts-title" title="Facts">
                            <Facts document={document.document} says={facts} links={links} canRecord={types !== undefined} open={open} onToggle={toggle} onClose={close} proposed={proposed} onPage={(page) => official && show(official.number, page)} />
                        </Panel>
                    )}
                    {(related.length > 0 || types) && (
                        <Panel id="related-title" title="Related documents">
                            {related.length > 0
                                ? <RelatedList document={document.document} related={related} onRemoved={() => heading.current?.focus()} />
                                : <p className="mt-1 text-sm text-muted-foreground">Such as an amendment, or what this Document replaces.</p>}
                            {types && <Button variant="outline" size="sm" className="mt-4" aria-expanded={open === 'related'} onClick={() => toggle('related')}>Add related document</Button>}
                            {open === 'related' && (
                                <InPlace as="h3" title="Add a related document" hint="Both Documents stay as they are. Only people who can open both see that they are related." onClose={close}>
                                    <RelateForm document={document.document} onClose={close} />
                                </InPlace>
                            )}
                        </Panel>
                    )}
                    <Panel id="access-title" title="Who can open it">
                        <p className="mt-1 text-sm text-muted-foreground">Whoever can open {folder.path} can open this Document.</p>
                        <WhyCanIOpen why={why} />
                        {everyone && (
                            <details className="mt-3 text-sm">
                                <summary className="w-fit cursor-pointer rounded-sm font-medium text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">
                                    Everyone who can open it
                                </summary>
                                <EveryoneList everyone={everyone} />
                            </details>
                        )}
                    </Panel>
                    {sharing && (
                        <Panel id="sharing-title" title="Shared outside">
                            <DocumentSharing document={document.document} sharing={sharing} official={official?.number ?? null} open={open === 'share'} onToggle={() => toggle('share')} onClose={close} />
                        </Panel>
                    )}
                    <Panel id="retention-title" title="Retention">
                        <DocumentRetention document={document.document} retention={retention} canChange={holds !== undefined && folder.level === 'manage'} open={open === 'retention'} onToggle={() => toggle('retention')} onClose={close} />
                    </Panel>
                    {holds && <Panel id="holds-title" title="Legal hold"><DocumentHolds document={document.document} holds={holds} /></Panel>}
                </div>
                {found.lines && <LineItems key={found.lines.found_in} document={document.document} found={found.lines} canAnswer={types !== undefined} />}
                {comments && <DocumentComments document={document.document} panel={comments} />}
                {/* Last, since it is the longest: on a phone the details come before it. */}
                {activity && <EntryPanel page={`/documents/${document.document}`} about={document.document} empty="Nothing has happened to this Document yet." panel={activity} />}
            </div>
        </CompanyLayout>
    );
}

function Panel({ id, title, children }: { id: string; title: string; children: ReactNode }) {
    return (
        <section aria-labelledby={id} className="min-w-0 rounded-lg border bg-card p-5">
            <h2 id={id} className="text-base font-semibold">{title}</h2>
            {children}
        </section>
    );
}

/** The one Version someone with View knows of. */
function OnlyOfficial({ document, official }: { document: string; official: OfficialVersion | null }) {
    return (
        <Panel id="version-title" title="Official Version">
            {official ? (
                <div className="mt-3">
                    <p className="font-medium">{versionName(official.number, official.labels)}</p>
                    <p className="mt-1 text-sm text-muted-foreground">Added {formatDate(official.added_at)}</p>
                    {official.unapproved && <p className="mt-2 text-sm text-muted-foreground">It was made Official without the approval this Document type asks for.</p>}
                    <SignatureNote signature={official.signature} />
                    <VersionFile document={document} number={official.number} file={official.file} />
                </div>
            ) : (
                <p className="mt-1 text-sm text-muted-foreground">This Document has no Official Version now.</p>
            )}
        </Panel>
    );
}

/** How its approval stands, step by step (W10.1, D-233). */
function ApprovalOf({ approval }: { approval: Approval }) {
    const line = approvalLine(approval);
    if (!line) return null;
    return (
        <div className="mt-3 rounded-md border bg-muted/40 px-3 py-2.5 text-sm">
            <p className="font-medium">{line}</p>
            <ol className="mt-1 list-decimal space-y-0.5 pl-5 text-muted-foreground">
                {approvalSteps(approval).map((step, index) => <li key={index} className="break-words">{step}</li>)}
            </ol>
            {approval.reason && <p className="mt-1.5 break-words whitespace-pre-line">Reason: {approval.reason}</p>}
            {approval.stuck && <p className="mt-1.5 text-warn">Nobody can take this step now: whoever it names doesn’t work here any more or can’t see this Draft. Stop asking, and ask again once that is put right.</p>}
        </div>
    );
}

/** That a signature is there and whether it is intact, never that it is valid (W14.9, D-227). */
function SignatureNote({ signature }: { signature: Signature }) {
    if (!signature) return null;
    const { line, meaning, careful } = signatureSaid(signature);
    return (
        <div className="mt-2 space-y-1">
            <Badge variant="secondary" className={careful ? 'text-warn' : ''}><SignatureIcon /> {line}</Badge>
            {meaning && <p className="text-sm text-muted-foreground">{meaning}</p>}
        </div>
    );
}

function AllVersions({ document, versions, shown, onShow, official, onTheWay, children }: { document: string; versions: VersionRow[]; shown: number | null; onShow: (number: number) => void; official: number | null; onTheWay: ReactNode; children: (version: VersionRow) => ReactNode }) {
    return (
        <section aria-labelledby="versions-title" className="min-w-0 rounded-lg border bg-card">
            <div className="p-5 pb-4">
                <h2 id="versions-title" className="text-base font-semibold">Versions</h2>
                <p className="mt-1 text-sm text-muted-foreground">Only one Version can be Official. People with View see only that one.</p>
            </div>
            {onTheWay}
            <ol className="divide-y border-t">
                {versions.map((version) => <VersionItem key={version.id} document={document} version={version} official={official} shown={version.number === shown} onShow={versions.length > 1 ? onShow : undefined}>{children(version)}</VersionItem>)}
            </ol>
        </section>
    );
}

function VersionItem({ document, version, official, shown, onShow, children }: { document: string; version: VersionRow; official: number | null; shown: boolean; onShow?: ((number: number) => void) | undefined; children: ReactNode }) {
    const { marked, reason } = version;
    const state = STATES[version.state];
    const base = basedOn(version, official);
    return (
        <li className="px-5 py-4">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <h3 className="text-sm font-semibold break-words">{versionName(version.number, version.labels)}</h3>
                <StatusLabel tone={state.tone}>{state.label}</StatusLabel>
                {version.unapproved && <StatusLabel tone="warn">Not approved</StatusLabel>}
                {base && !version.out_of_date && <span className="text-xs text-muted-foreground">{base}</span>}
            </div>
            {base && version.out_of_date && (
                <p className="mt-1 flex items-start gap-1.5 text-sm text-warn"><TriangleAlert className="mt-0.5 size-4 shrink-0" aria-hidden />{base}</p>
            )}
            <p className="mt-1 text-sm text-muted-foreground">Added by {whoName(version.added_by)}, {formatDate(version.added_at)}{version.capture && `. ${captureSaid(version.capture)}.`}{version.of_scan && `${version.capture ? '' : '.'} It was split off a scan: ${pagesSaid(readPages(version.of_scan))}.`}</p>
            {version.same_as !== null && <p className="mt-1 text-sm text-muted-foreground">The same file as v{version.same_as}</p>}
            <SignatureNote signature={version.signature} />
            {marked && (
                <p className="mt-1 text-sm text-muted-foreground">
                    {version.state === 'withdrawn' ? 'Withdrawn' : 'Marked Official'} by {whoName(marked.by)}, {formatDate(marked.at)}
                </p>
            )}
            {reason && <p className="mt-1 text-sm break-words whitespace-pre-line">Reason: {reason}</p>}
            {marked?.note && <p className="mt-1 text-sm break-words whitespace-pre-line">Note: {marked.note}</p>}
            <VersionFile document={document} number={version.number} file={version.file} changes>
                {onShow && (shown
                    ? <p className="text-sm text-muted-foreground">Shown in the preview</p>
                    : <Button variant="ghost" size="sm" aria-label={`Preview v${version.number}`} onClick={() => onShow(version.number)}>Preview</Button>)}
            </VersionFile>
            {version.approval && <ApprovalOf approval={version.approval} />}
            {children}
        </li>
    );
}

function Details({ document, found }: { document: DocumentDetails; found: FoundReference | null }) {
    const { standard } = document;
    const { paper } = standard;
    const rows: { label: string; value: string | null; mono?: boolean }[] = [
        { label: 'Type', value: document.type_name },
        { label: 'Reference', value: standard.reference, mono: true },
        { label: 'Document date', value: standard.document_date && formatDay(standard.document_date) },
        { label: 'Amount', value: standard.amount && formatAmount(standard.amount.amount, standard.amount.currency) },
        { label: 'Expiry date', value: standard.expiry_date && formatDay(standard.expiry_date) },
        { label: 'Event date', value: standard.event_date && formatDay(standard.event_date) },
        { label: 'Review date', value: standard.review_date && formatDay(standard.review_date) },
        ...document.fields.map((field) => ({
            label: field.label,
            // A field's own kind says what its value is: text is shown as typed.
            value: field.kind === 'text' || field.kind === 'choice' ? (field.value as string | null) : valueText(field.value),
        })),
        { label: 'Sensitivity label', value: standard.sensitivity && sensitivityLabel(standard.sensitivity) },
    ];
    const recorded = rows.filter((row) => row.value !== null && row.value !== '');
    const missing = rows.filter((row) => row.value === null || row.value === '').map((row) => row.label);

    return (
        <Panel id="details-title" title="Details">
            <dl className="mt-3 grid gap-3 text-sm">
                {recorded.map((row, index) => (
                    <div key={`${index} ${row.label}`}>
                        <dt className="text-xs text-muted-foreground">{row.label}</dt>
                        <dd className={row.mono ? 'mt-0.5 font-mono text-[0.8125rem] break-all' : 'mt-0.5 break-words whitespace-pre-line tabular-nums'}>{row.value}</dd>
                    </div>
                ))}
            </dl>
            {missing.length > 0 && <p className="mt-4 text-xs text-muted-foreground">Not recorded: {missing.join(', ')}.</p>}
            {found && !standard.reference && <UseReference document={document} found={found} />}

            <h3 className="mt-5 border-t pt-4 text-sm font-semibold">Paper original</h3>
            <p className="mt-1 text-sm">{paperLine(paper.original) ?? <span className="text-muted-foreground">Not recorded</span>}</p>
            {(paper.location ?? paper.keeper) && (
                <dl className="mt-3 grid gap-3 text-sm">
                    {paper.location && <div><dt className="text-xs text-muted-foreground">Where it is</dt><dd className="mt-0.5 break-words">{paper.location}</dd></div>}
                    {paper.keeper && <div><dt className="text-xs text-muted-foreground">Who keeps it</dt><dd className="mt-0.5 break-words">{paper.keeper}</dd></div>}
                </dl>
            )}
        </Panel>
    );
}
