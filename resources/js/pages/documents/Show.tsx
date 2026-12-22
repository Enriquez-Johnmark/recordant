// The Document page (W2.13, D-158): what one filed Document is, its
// Versions, its details, where the paper is, who can open it and what
// happened to it. The server sends only what the person's level allows:
// someone with View gets the Official Version and no Activity, and nothing
// here may hint that there is more.
import { Head, Link, usePage } from '@inertiajs/react';
import { ArrowLeft, ChevronRight, CircleCheck } from 'lucide-react';
import { Fragment, type ReactNode } from 'react';
import { DocumentActivity } from '@/components/document-activity';
import { StatusLabel } from '@/components/status-label';
import { type Everyone, EveryoneList, WhyCanIOpen } from '@/components/who-can-open';
import CompanyLayout from '@/layouts/CompanyLayout';
import {
    type ActivityPanel,
    type DocumentDetails,
    type InFolder,
    type OfficialVersion,
    paperLine,
    STATES,
    valueText,
    versionName,
    type VersionRow,
    type Versions,
    whoName,
} from '@/lib/document-page';
import { folderUrl, type Reason } from '@/lib/folders';
import { formatAmount, formatDate, formatDay } from '@/lib/format';
import { sensitivityLabel } from '@/lib/sensitivity';

type Props = {
    document: DocumentDetails;
    folder: InFolder;
    versions: Versions;
    /** Not there at all with View. */
    activity?: ActivityPanel;
    why: Reason[];
    /** Only with Manage. */
    everyone?: Everyone;
};

export default function Show({ document, folder, versions, activity, why, everyone }: Props) {
    const flash = usePage().flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;
    const official = 'all' in versions ? versions.all.find((version) => version.state === 'official') : versions.official;
    const { standard } = document;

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

            <header className="mt-2">
                <h1 className="text-2xl font-semibold tracking-tight break-words">{document.title}</h1>
                <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-2 text-sm">
                    <span className="text-muted-foreground">{document.type_name}</span>
                    <StatusLabel tone={official ? 'ok' : 'neutral'}>{official ? `Official: v${official.number}` : 'No Official version'}</StatusLabel>
                    {document.expired && standard.expiry_date && <StatusLabel tone="warn">{`Expired ${formatDay(standard.expiry_date)}`}</StatusLabel>}
                </div>
            </header>

            <output aria-live="polite" className="block">
                {status && (
                    <p className="mt-6 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok">
                        <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden />
                        {status}
                    </p>
                )}
            </output>

            <div className="mt-8 grid items-start gap-6 lg:grid-cols-[minmax(0,1fr)_20rem] lg:grid-rows-[auto_1fr]">
                {'all' in versions ? <AllVersions versions={versions.all} /> : <OnlyOfficial official={versions.official} />}
                <div className="grid min-w-0 gap-6 lg:row-span-2">
                    <Details document={document} />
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
                </div>
                {/* Last, since it is the longest: on a phone the details come before it. */}
                {activity && <DocumentActivity document={document.document} panel={activity} />}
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
function OnlyOfficial({ official }: { official: OfficialVersion | null }) {
    return (
        <Panel id="version-title" title="Official Version">
            {official ? (
                <div className="mt-3">
                    <p className="font-medium">{versionName(official.number, official.labels)}</p>
                    <p className="mt-1 text-sm text-muted-foreground">Added {formatDate(official.added_at)}</p>
                </div>
            ) : (
                <p className="mt-1 text-sm text-muted-foreground">This Document has no Official Version now.</p>
            )}
        </Panel>
    );
}

function AllVersions({ versions }: { versions: VersionRow[] }) {
    return (
        <section aria-labelledby="versions-title" className="min-w-0 rounded-lg border bg-card">
            <div className="p-5 pb-4">
                <h2 id="versions-title" className="text-base font-semibold">Versions</h2>
                <p className="mt-1 text-sm text-muted-foreground">Only one Version can be Official. People with View see only that one.</p>
            </div>
            <ol className="divide-y border-t">
                {versions.map((version) => <VersionItem key={version.id} version={version} />)}
            </ol>
        </section>
    );
}

function VersionItem({ version }: { version: VersionRow }) {
    const { marked, reason } = version;
    const state = STATES[version.state];
    return (
        <li className="px-5 py-4">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <h3 className="text-sm font-semibold break-words">{versionName(version.number, version.labels)}</h3>
                <StatusLabel tone={state.tone}>{state.label}</StatusLabel>
                {version.based_on !== null && <span className="text-xs text-muted-foreground">Based on v{version.based_on}</span>}
            </div>
            <p className="mt-1 text-sm text-muted-foreground">Added by {whoName(version.added_by)}, {formatDate(version.added_at)}</p>
            {marked && (
                <p className="mt-1 text-sm text-muted-foreground">
                    {version.state === 'withdrawn' ? 'Withdrawn' : 'Marked Official'} by {whoName(marked.by)}, {formatDate(marked.at)}
                </p>
            )}
            {reason && <p className="mt-1 text-sm break-words whitespace-pre-line">Reason: {reason}</p>}
            {marked?.note && <p className="mt-1 text-sm break-words whitespace-pre-line">Note: {marked.note}</p>}
        </li>
    );
}

function Details({ document }: { document: DocumentDetails }) {
    const { standard } = document;
    const { paper } = standard;
    const rows: { label: string; value: string | null; mono?: boolean }[] = [
        { label: 'Type', value: document.type_name },
        { label: 'Reference', value: standard.reference, mono: true },
        { label: 'Document date', value: standard.document_date && formatDay(standard.document_date) },
        { label: 'Amount', value: standard.amount && formatAmount(standard.amount.amount, standard.amount.currency) },
        { label: 'Expiry date', value: standard.expiry_date && formatDay(standard.expiry_date) },
        { label: 'Event date', value: standard.event_date && formatDay(standard.event_date) },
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
