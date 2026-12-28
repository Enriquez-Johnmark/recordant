// A Contact's page (W6.1, D-163): what is recorded of it, who to ask for
// there, and, for those who may change it, what happened to it. A person's
// TIN is sent only to them; the others are told that one is on record.
import { Head, Link, router, usePage } from '@inertiajs/react';
import { ArrowLeft } from 'lucide-react';
import { type ReactNode, useCallback, useRef, useState } from 'react';
import { ContactForm } from '@/components/contact-form';
import { EntryPanel } from '@/components/entry-panel';
import { FlashStatus } from '@/components/flash-status';
import { InPlace, useOneOpen } from '@/components/in-place';
import { MergedPanel, MergeForm } from '@/components/merges';
import { ProjectStatusLabel, useProjectWord } from '@/components/project-parts';
import { RecordDocuments } from '@/components/record-documents';
import { RecordNeeds } from '@/components/record-needs';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import CompanyLayout from '@/layouts/CompanyLayout';
import { type Contact, type ContactPerson, kindLabel, tinLine } from '@/lib/contacts';
import { type ActivityPanel, type Arriving, whoName } from '@/lib/document-page';
import { factsUrl } from '@/lib/facts';
import { formatCount, formatDate } from '@/lib/format';
import type { MergedRecord } from '@/lib/merges';
import { type ListedProject, projectsUrl } from '@/lib/projects';
import type { Attach, RecordDocuments as List } from '@/lib/record-documents';
import { answered, type OpenRequest, type RecordChecklist, type Requests } from '@/lib/requests';
import type { SharedProps } from '@/types';

type Props = {
    contact: Contact;
    can_change: boolean;
    /** The duplicates that were merged into it (W14.13). */
    merged: MergedRecord[];
    /** The first few of its Projects, those not closed first (W6.2). */
    projects: { projects: ListedProject[]; total: number };
    /** The Documents linked to it that the reader can open (W6.4). */
    documents: List;
    attach: Attach | null;
    arriving: Arriving[];
    checklist: RecordChecklist;
    /** The open ones (W10.3); none for someone who may only look. */
    requests?: Requests;
    /** Not there at all for someone who may only look. */
    activity?: ActivityPanel;
};

export default function Show({ contact, can_change: canChange, merged, projects, documents, attach, arriving, checklist, requests, activity }: Props) {
    const { props: { auth }, url } = usePage<SharedProps>();
    const [answering, setAnswering] = useState<OpenRequest | null>(() => answered(url, requests?.open ?? []));
    const heading = useRef<HTMLHeadingElement>(null);
    const { open, toggle, close } = useOneOpen<'edit' | 'merge' | 'delete'>(useCallback(() => heading.current, []));

    const kept = { to: 'contact', id: contact.id, name: contact.name } as const;

    return (
        <CompanyLayout>
            <Head title={contact.name} />

            <Link href="/contacts" className="inline-flex items-center gap-x-1 rounded-sm text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
                <ArrowLeft className="size-3.5 shrink-0" aria-hidden /><span className="sr-only">Back to </span>Contacts
            </Link>

            <header className="mt-2 flex flex-wrap items-start justify-between gap-x-6 gap-y-4">
                <div className="min-w-0">
                    <h1 ref={heading} tabIndex={-1} className="text-2xl font-semibold tracking-tight break-words outline-none">{contact.name}</h1>
                    <div className="mt-2 flex flex-wrap items-center gap-2 text-sm">
                        <span className="text-muted-foreground">{kindLabel(contact.kind)}</span>
                        {contact.client && <Badge variant="secondary">Client</Badge>}
                        {contact.supplier && <Badge variant="secondary">Supplier</Badge>}
                    </div>
                </div>
                <div className="flex flex-wrap gap-2">
                    {canChange && <Button aria-expanded={open === 'edit'} onClick={() => toggle('edit')}>Edit</Button>}
                    <Button asChild variant="outline"><Link href={factsUrl({ to: 'contact', id: contact.id })}>Facts</Link></Button>
                    {auth.can.admin && <Button variant="ghost" aria-expanded={open === 'merge'} onClick={() => toggle('merge')}>Merge duplicate</Button>}
                    {auth.can.admin && <Button variant="ghost" aria-expanded={open === 'delete'} onClick={() => toggle('delete')}>Delete</Button>}
                </div>
            </header>

            {open === 'edit' && canChange && (
                <InPlace as="h2" title="Edit this Contact" onClose={close}>
                    <Editing contact={contact} onClose={close} />
                </InPlace>
            )}
            {open === 'merge' && <MergeForm kept={kept} onClose={close} />}
            {open === 'delete' && <InPlace as="h2" title="Delete this Contact?" hint="It leaves the list for everyone. Company admins can restore it from Deleted Contacts." onClose={close}><ConfirmDelete contact={contact} onClose={close} /></InPlace>}
            <FlashStatus />

            <div className="mt-8 grid items-start gap-6 lg:grid-cols-[minmax(0,1fr)_20rem] lg:grid-rows-[auto_1fr]">
                <div className="grid min-w-0 gap-6">
                    <RecordDocuments path={`/contacts/${contact.id}`} templates={`/templates?contact=${contact.id}`} documents={documents} attach={attach} arriving={arriving} answering={answering} onAnswered={() => setAnswering(null)} />
                    <RecordNeeds path={`/contacts/${contact.id}`} checklist={checklist} requests={requests ?? null} attach={attach} answering={answering} onAnswer={setAnswering} />
                    <People people={contact.people} />
                    <Projects of={contact.id} projects={projects.projects} total={projects.total} />
                </div>
                <div className="grid min-w-0 gap-6 lg:row-span-2"><Details contact={contact} /><MergedPanel kept={kept} merged={merged} canUndo={auth.can.admin} onUndone={() => heading.current?.focus()} /></div>
                {/* Last, since it is the longest: on a phone the details come before it. */}
                {activity && <EntryPanel page={`/contacts/${contact.id}`} about={contact.id} empty="Nothing has happened to this Contact yet." panel={activity} />}
            </div>
        </CompanyLayout>
    );
}

/** The form, started anew from the page's Contact when an older save was refused. */
function Editing({ contact, onClose }: { contact: Contact; onClose: () => void }) {
    const [attempt, setAttempt] = useState(0);
    return <ContactForm key={attempt} contact={contact} onClose={onClose} onStartAgain={() => router.reload({ onSuccess: () => setAttempt((now) => now + 1) })} />;
}

function ConfirmDelete({ contact, onClose }: { contact: Contact; onClose: () => void }) {
    const [busy, setBusy] = useState(false);
    const first = useCallback((button: HTMLButtonElement | null) => button?.focus(), []);
    return (
        <div className="flex flex-wrap gap-2">
            <Button ref={first} disabled={busy} onClick={() => router.delete(`/contacts/${contact.id}`, { onStart: () => setBusy(true), onFinish: () => setBusy(false) })}>{busy ? 'Deleting…' : 'Delete Contact'}</Button>
            <Button variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button>
        </div>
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

const link = 'rounded-sm text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring';

const mail = (address: string) => <a href={`mailto:${encodeURI(address)}`} className={`${link} break-all`}>{address}</a>;

function People({ people }: { people: ContactPerson[] }) {
    return (
        <Panel id="people-title" title="Contact persons">
            {people.length === 0 ? <p className="mt-1 text-sm text-muted-foreground">Nobody is recorded yet.</p> : (
                <ul className="mt-3 divide-y border-t">
                    {people.map((person, index) => (
                        <li key={`${index} ${person.name}`} className="py-3 text-sm last:pb-0">
                            <p className="break-words"><span className="font-medium">{person.name}</span>{person.job && <span className="text-muted-foreground"> · {person.job}</span>}</p>
                            {(person.email ?? person.phone) && (
                                <p className="mt-1 flex flex-wrap gap-x-4 gap-y-1">
                                    {person.email && mail(person.email)}
                                    {person.phone && <span className="break-words tabular-nums">{person.phone}</span>}
                                </p>
                            )}
                        </li>
                    ))}
                </ul>
            )}
        </Panel>
    );
}

/** Its Projects, by the company's own word for them. */
function Projects({ of, projects, total }: { of: string; projects: ListedProject[]; total: number }) {
    const { many } = useProjectWord();
    return (
        <Panel id="projects-title" title={many}>
            {projects.length === 0 ? <p className="mt-1 text-sm text-muted-foreground">None yet.</p> : (
                <ul className="mt-3 divide-y border-t">
                    {projects.map((project) => (
                        <li key={project.id} className="flex flex-wrap items-start justify-between gap-x-4 gap-y-1 py-3 text-sm last:pb-0">
                            <p className="min-w-0 break-words"><Link href={`/projects/${project.id}`} className={link}>{project.name}</Link>{project.code && <span className="text-muted-foreground"> · {project.code}</span>}</p>
                            <ProjectStatusLabel status={project.status} />
                        </li>
                    ))}
                </ul>
            )}
            {total > projects.length && <Link href={projectsUrl({ contact: of, status: 'all' })} className={`${link} mt-3 inline-block text-sm`}>See all {formatCount(total)}</Link>}
        </Panel>
    );
}

function Details({ contact }: { contact: Contact }) {
    const tin = tinLine(contact);
    const rows: { label: string; value: ReactNode }[] = [
        { label: 'TIN', value: tin && (contact.tin === null ? <>{tin}. Only people who can change Contacts see a person’s TIN.</> : <span className="font-mono text-[0.8125rem]">{tin}</span>) },
        { label: 'Address', value: contact.address },
        { label: 'Email', value: contact.email && mail(contact.email) },
        { label: 'Phone', value: contact.phone },
    ];
    const missing = rows.filter(({ value }) => !value).map(({ label }) => label);
    const recorded = rows.filter(({ value }) => value);
    return (
        <Panel id="details-title" title="Details">
            {recorded.length > 0 && (
                <dl className="mt-3 grid gap-3 text-sm">
                    {recorded.map(({ label, value }) => (
                        <div key={label}>
                            <dt className="text-xs text-muted-foreground">{label}</dt>
                            <dd className="mt-0.5 break-words whitespace-pre-line tabular-nums">{value}</dd>
                        </div>
                    ))}
                </dl>
            )}
            {missing.length > 0 && <p className="mt-4 text-xs text-muted-foreground">Not recorded: {missing.join(', ')}.</p>}
            <p className="mt-4 border-t pt-3 text-xs text-muted-foreground">
                {contact.imported ? 'Imported' : 'Added'} by {whoName(contact.added_by)}, {formatDate(contact.added_at)}.
            </p>
        </Panel>
    );
}
