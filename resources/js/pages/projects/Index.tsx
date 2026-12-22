// The Projects page (W6.2, D-164): the work the company's Documents belong
// to, by name, under the company's own word for it. It opens on those not
// closed. Everyone who works in the company sees it; adding one is for those
// who can file Documents, the deleted ones and the word for company admins.
import { Head, Link, router, usePage } from '@inertiajs/react';
import { type FormEvent, useCallback, useRef, useState } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { InPlace, useOneOpen } from '@/components/in-place';
import { ProjectForm } from '@/components/project-form';
import { ProjectStatusLabel, useProjectWord } from '@/components/project-parts';
import { ProjectWordForm } from '@/components/project-word-form';
import { Blank, ListPages } from '@/components/record-list';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatCount } from '@/lib/format';
import { type AskedProjects, daysOf, type ListedProject, type ProjectsPanel, projectsUrl, SHOWN } from '@/lib/projects';
import type { SharedProps } from '@/types';

export default function Index({ panel, can_change: canChange, today }: { panel: ProjectsPanel; can_change: boolean; today: string }) {
    const { auth } = usePage<SharedProps>().props;
    const { one, many } = useProjectWord();
    const heading = useRef<HTMLHeadingElement>(null);
    const { open, toggle, close } = useOneOpen<'new' | 'word'>(useCallback(() => heading.current, []));

    return (
        <CompanyLayout>
            <Head title={many} />

            <header className="flex flex-wrap items-start justify-between gap-x-6 gap-y-4">
                <div className="min-w-0">
                    <h1 ref={heading} tabIndex={-1} className="text-2xl font-semibold tracking-tight break-words outline-none">{many}</h1>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">The work your Documents belong to, and who it is for.</p>
                </div>
                {(canChange || auth.can.admin) && (
                    <div className="flex flex-wrap gap-2">
                        {canChange && <Button aria-expanded={open === 'new'} onClick={() => toggle('new')}>New {one}</Button>}
                        {auth.can.admin && <Button variant="outline" aria-expanded={open === 'word'} onClick={() => toggle('word')}>Change the word</Button>}
                        {auth.can.admin && <Button variant="ghost" asChild><Link href="/projects/deleted">Deleted {many}</Link></Button>}
                    </div>
                )}
            </header>

            {open === 'new' && <InPlace as="h2" title={`New ${one}`} onClose={close}><ProjectForm project={null} today={today} onClose={close} /></InPlace>}
            {open === 'word' && <InPlace as="h2" title={`What does your company call ${many}?`} hint="The word changes for everyone in the company at once, wherever it is used." onClose={close}><ProjectWordForm onClose={close} /></InPlace>}
            <FlashStatus />

            {panel.any ? <List panel={panel} /> : (
                <section className="mt-8 max-w-prose rounded-lg border bg-card p-6">
                    <h2 className="text-base font-semibold">No {many} yet</h2>
                    <p className="mt-1 text-sm text-muted-foreground">
                        {canChange ? 'Add the work you do for your clients, or your own, so its Documents can be found together.' : 'They appear here once someone adds them.'}
                    </p>
                </section>
            )}
        </CompanyLayout>
    );
}

function List({ panel }: { panel: ProjectsPanel }) {
    const { one, many } = useProjectWord();
    const { asked, projects, total } = panel;
    const summary = useRef<HTMLParagraphElement>(null);
    const narrowed = asked.q !== null || asked.contact !== null;

    function clear() {
        router.get(projectsUrl({ status: asked.status }), {}, { preserveState: true, preserveScroll: true, onSuccess: () => summary.current?.focus() });
    }

    return (
        <section aria-label={`All ${many}`} className="@container mt-8 rounded-lg border bg-card">
            <Search asked={asked} />
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-t px-5 py-3 sm:px-6">
                <p ref={summary} tabIndex={-1} aria-live="polite" className="min-w-0 rounded-sm text-sm font-medium break-words tabular-nums outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50">
                    {formatCount(total)} {total === 1 ? one : many}{panel.contact !== null && ` of ${panel.contact}`}
                </p>
                {narrowed && <Button variant="ghost" size="xs" onClick={clear}>Clear search</Button>}
            </div>
            {total === 0 ? (
                <div className="border-t p-5 sm:p-6">
                    <h2 className="text-base font-semibold">Nothing matches</h2>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">{asked.status === 'all' ? 'Search for part of a name, a code or the name of its Contact.' : 'Search for part of a name, a code or the name of its Contact, or choose All to include every status.'}</p>
                </div>
            ) : (
                <>
                    <Rows projects={projects} />
                    <Stack projects={projects} />
                    <ListPages page={panel.page} perPage={panel.per_page} shown={projects.length} total={total} url={(page) => projectsUrl(asked, page)} />
                </>
            )}
        </section>
    );
}

function Search({ asked }: { asked: AskedProjects }) {
    const { many } = useProjectWord();
    const [text, setText] = useState(asked.q ?? '');
    const [applied, setApplied] = useState(asked);

    // A new list came back: the box shows what was searched for.
    if (applied !== asked) {
        setApplied(asked);
        setText(asked.q ?? '');
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        router.get(projectsUrl({ ...asked, q: text }), {}, { preserveState: true, preserveScroll: true });
    }

    return (
        <div className="grid gap-4 px-5 py-4 sm:px-6">
            <search aria-label={many}><form onSubmit={submit} className="grid items-end gap-3 @lg:grid-cols-[minmax(0,1fr)_auto]">
                <div className="grid min-w-0 gap-1.5">
                    <Label htmlFor="projects-q">Name, code or Contact</Label>
                    <Input id="projects-q" type="search" maxLength={200} autoComplete="off" value={text} onChange={(e) => setText(e.target.value)} />
                </div>
                <Button type="submit" variant="outline" className="justify-self-start">Search</Button>
            </form></search>
            <nav aria-label="By status" className="-mx-2 flex flex-wrap gap-1">
                {SHOWN.map(({ value, label }) => (
                    <Button key={value} variant={asked.status === value ? 'secondary' : 'ghost'} size="sm" className="px-2 @lg:px-3" asChild>
                        <Link href={projectsUrl({ ...asked, status: value })} preserveState preserveScroll aria-current={asked.status === value ? 'true' : undefined}>{label}</Link>
                    </Button>
                ))}
            </nav>
        </div>
    );
}

const link = 'rounded-sm break-words underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring';

function Name({ project }: { project: ListedProject }) {
    return <Link href={`/projects/${project.id}`} className={`${link} font-medium`}>{project.name}</Link>;
}

/** Its main Contact, with its page while it has one. */
function Contact({ project }: { project: ListedProject }) {
    if (project.contact === null) return <Blank />;
    if (project.contact_deleted) return <span className="break-words">{project.contact} <span className="text-muted-foreground">(deleted)</span></span>;
    return <Link href={`/contacts/${project.contact_id}`} className={link}>{project.contact}</Link>;
}

/** The list as a table, where there is room for one. */
function Rows({ projects }: { projects: ListedProject[] }) {
    const { many } = useProjectWord();
    return (
        <div className="relative hidden overflow-x-auto border-t @2xl:block">
            <table className="w-full text-sm">
                <caption className="sr-only">{many} by name, the closed ones last</caption>
                <thead className="bg-muted text-left">
                    <tr className="border-b">
                        {['Name', 'Code', 'Contact', 'Status', 'Dates'].map((label) => (
                            <th key={label} scope="col" className="h-10 px-3 font-medium whitespace-nowrap text-muted-foreground first:pl-5 last:pr-5 sm:first:pl-6 sm:last:pr-6">{label}</th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {projects.map((project) => (
                        <tr key={project.id} className="border-b align-top transition-colors last:border-0 hover:bg-muted/50">
                            <td className="min-w-48 py-3 pr-3 pl-5 sm:pl-6"><Name project={project} /></td>
                            <td className="max-w-48 px-3 py-3 break-words tabular-nums">{project.code ?? <Blank />}</td>
                            <td className="min-w-40 px-3 py-3"><Contact project={project} /></td>
                            <td className="px-3 py-3"><ProjectStatusLabel status={project.status} /></td>
                            <td className="min-w-36 py-3 pr-5 pl-3 tabular-nums sm:pr-6">{daysOf(project) ?? <Blank />}</td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

/** The same list on a narrow screen: each one's facts under its name. */
function Stack({ projects }: { projects: ListedProject[] }) {
    const { many } = useProjectWord();
    return (
        <ul aria-label={`${many} by name`} className="divide-y border-t @2xl:hidden">
            {projects.map((project) => {
                const days = daysOf(project);
                return (
                    <li key={project.id} className="grid gap-1 px-5 py-4 text-sm sm:px-6">
                        <div className="flex items-start justify-between gap-3"><span className="min-w-0"><Name project={project} /></span><ProjectStatusLabel status={project.status} /></div>
                        {project.contact !== null && <p><Contact project={project} /></p>}
                        {(project.code ?? days) && <p className="break-words text-muted-foreground tabular-nums">{[project.code, days].filter(Boolean).join(' · ')}</p>}
                    </li>
                );
            })}
        </ul>
    );
}
