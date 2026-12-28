// A Project's page (W6.2, D-164): what is recorded of it and, for those who
// may change it, what happened to it.
import { Head, Link, router, usePage } from '@inertiajs/react';
import { ArrowLeft } from 'lucide-react';
import { type ReactNode, useCallback, useRef, useState } from 'react';
import { EntryPanel } from '@/components/entry-panel';
import { FlashStatus } from '@/components/flash-status';
import { InPlace, useOneOpen } from '@/components/in-place';
import { MergedPanel, MergeForm } from '@/components/merges';
import { ProjectForm } from '@/components/project-form';
import { ProjectStatusLabel, useProjectWord } from '@/components/project-parts';
import { RecordDocuments } from '@/components/record-documents';
import { RecordNeeds } from '@/components/record-needs';
import { Button } from '@/components/ui/button';
import CompanyLayout from '@/layouts/CompanyLayout';
import { type ActivityPanel, type Arriving, whoName } from '@/lib/document-page';
import { factsUrl } from '@/lib/facts';
import { formatDate, formatDay } from '@/lib/format';
import type { MergedRecord } from '@/lib/merges';
import type { Project } from '@/lib/projects';
import type { Attach, RecordDocuments as List } from '@/lib/record-documents';
import { answered, type OpenRequest, type RecordChecklist, type Requests } from '@/lib/requests';
import type { SharedProps } from '@/types';

type Props = {
    project: Project;
    can_change: boolean;
    /** The duplicates that were merged into it (W14.13). */
    merged: MergedRecord[];
    /** The day in Manila. */
    today: string;
    /** The Documents linked to it that the reader can open (W6.4). */
    documents: List;
    attach: Attach | null;
    arriving: Arriving[];
    checklist: RecordChecklist;
    /** The open ones (W10.3); none for someone who may only look. */
    requests?: Requests;
    /** None for someone who may only look. */
    activity: ActivityPanel | null;
};

export default function Show({ project, can_change: canChange, merged, today, documents, attach, arriving, checklist, requests, activity }: Props) {
    const { props: { auth }, url } = usePage<SharedProps>();
    const [answering, setAnswering] = useState<OpenRequest | null>(() => answered(url, requests?.open ?? []));
    const { one, many } = useProjectWord();
    const heading = useRef<HTMLHeadingElement>(null);
    const { open, toggle, close } = useOneOpen<'edit' | 'merge' | 'delete'>(useCallback(() => heading.current, []));

    const kept = { to: 'project', id: project.id, name: project.name } as const;

    return (
        <CompanyLayout>
            <Head title={project.name} />

            <Link href="/projects" className="inline-flex items-center gap-x-1 rounded-sm text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
                <ArrowLeft className="size-3.5 shrink-0" aria-hidden /><span className="sr-only">Back to </span>{many}
            </Link>

            <header className="mt-2 flex flex-wrap items-start justify-between gap-x-6 gap-y-4">
                <div className="min-w-0">
                    <h1 ref={heading} tabIndex={-1} className="text-2xl font-semibold tracking-tight break-words outline-none">{project.name}</h1>
                    <div className="mt-2 flex flex-wrap items-center gap-2 text-sm">
                        <ProjectStatusLabel status={project.status} />
                        {project.code && <span className="break-words text-muted-foreground tabular-nums">{project.code}</span>}
                    </div>
                </div>
                <div className="flex flex-wrap gap-2">
                    {canChange && <Button aria-expanded={open === 'edit'} onClick={() => toggle('edit')}>Edit</Button>}
                    <Button asChild variant="outline"><Link href={factsUrl({ to: 'project', id: project.id })}>Facts</Link></Button>
                    {auth.can.admin && <Button variant="ghost" aria-expanded={open === 'merge'} onClick={() => toggle('merge')}>Merge duplicate</Button>}
                    {auth.can.admin && <Button variant="ghost" aria-expanded={open === 'delete'} onClick={() => toggle('delete')}>Delete</Button>}
                </div>
            </header>

            {open === 'edit' && canChange && <InPlace as="h2" title={`Edit this ${one}`} onClose={close}><Editing project={project} today={today} onClose={close} /></InPlace>}
            {open === 'merge' && <MergeForm kept={kept} onClose={close} />}
            {open === 'delete' && <InPlace as="h2" title={`Delete this ${one}?`} hint={`It leaves the list for everyone. Company admins can restore it from Deleted ${many}.`} onClose={close}><ConfirmDelete project={project} onClose={close} /></InPlace>}
            <FlashStatus />

            <div className="mt-8 grid items-start gap-6 lg:grid-cols-[minmax(0,1fr)_20rem] lg:grid-rows-[auto_1fr]">
                <div className="grid min-w-0 gap-6">
                    <RecordDocuments path={`/projects/${project.id}`} templates={`/templates?project=${project.id}`} documents={documents} attach={attach} arriving={arriving} answering={answering} onAnswered={() => setAnswering(null)} />
                    <RecordNeeds path={`/projects/${project.id}`} checklist={checklist} requests={requests ?? null} attach={attach} answering={answering} onAnswer={setAnswering} />
                </div>
                <div className="grid min-w-0 gap-6 lg:row-span-2"><Details project={project} /><MergedPanel kept={kept} merged={merged} canUndo={auth.can.admin} onUndone={() => heading.current?.focus()} /></div>
                {activity && <EntryPanel page={`/projects/${project.id}`} about={project.id} empty="Nothing has happened to it yet." panel={activity} />}
            </div>
        </CompanyLayout>
    );
}

/** The form, started anew from the page's Project when an older save was refused. */
function Editing({ project, today, onClose }: { project: Project; today: string; onClose: () => void }) {
    const [attempt, setAttempt] = useState(0);
    return <ProjectForm key={attempt} project={project} today={today} onClose={onClose} onStartAgain={() => router.reload({ onSuccess: () => setAttempt((now) => now + 1) })} />;
}

function ConfirmDelete({ project, onClose }: { project: Project; onClose: () => void }) {
    const { one } = useProjectWord();
    const [busy, setBusy] = useState(false);
    const first = useCallback((button: HTMLButtonElement | null) => button?.focus(), []);
    return (
        <div className="flex flex-wrap gap-2">
            <Button ref={first} disabled={busy} onClick={() => router.delete(`/projects/${project.id}`, { onStart: () => setBusy(true), onFinish: () => setBusy(false) })}>{busy ? 'Deleting…' : `Delete ${one}`}</Button>
            <Button variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button>
        </div>
    );
}

const link = 'rounded-sm text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring';

function Details({ project }: { project: Project }) {
    const contact = project.contact !== null && (project.contact_deleted
        ? <>{project.contact} <span className="text-muted-foreground">(deleted)</span></>
        : <Link href={`/contacts/${project.contact_id}`} className={link}>{project.contact}</Link>);
    const rows: { label: string; value: ReactNode }[] = [
        { label: 'Main Contact', value: contact },
        { label: 'Code', value: project.code },
        { label: 'Start date', value: project.starts_on && formatDay(project.starts_on) },
        { label: 'End date', value: project.ends_on && formatDay(project.ends_on) },
    ];
    const missing = rows.filter(({ value }) => !value).map(({ label }) => label);
    const recorded = rows.filter(({ value }) => value);
    return (
        <section aria-labelledby="details-title" className="min-w-0 rounded-lg border bg-card p-5">
            <h2 id="details-title" className="text-base font-semibold">Details</h2>
            {recorded.length > 0 && (
                <dl className="mt-3 grid gap-3 text-sm">
                    {recorded.map(({ label, value }) => (
                        <div key={label}>
                            <dt className="text-xs text-muted-foreground">{label}</dt>
                            <dd className="mt-0.5 break-words tabular-nums">{value}</dd>
                        </div>
                    ))}
                </dl>
            )}
            {missing.length > 0 && <p className="mt-4 text-xs text-muted-foreground">Not recorded: {missing.join(', ')}.</p>}
            <p className="mt-4 border-t pt-3 text-xs text-muted-foreground">Added by {whoName(project.added_by)}, {formatDate(project.added_at)}.</p>
        </section>
    );
}
