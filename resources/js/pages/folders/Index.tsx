// The Folders page (W2.7, D-151): the Folders the person can open, as a
// tree, and the one chosen beside it on two tabs, each with its own address
// (W2.13, D-158): its Documents first, then who can open it and its
// settings. On a screen too narrow for both, the tree folds into a button so
// the list comes first.
import { Head, Link, usePage } from '@inertiajs/react';
import { cn } from 'cn';
import { ChevronDown, CircleCheck, Folder, FolderInput, FolderKey, FolderLock, FolderPlus, KeyRound, Lock } from 'lucide-react';
import { useState } from 'react';
import { type AccessPanel, type ClosedFolder, ClosedFolders, FolderAccess, NameForm } from '@/components/folder-access';
import { FolderDocuments } from '@/components/folder-documents';
import { InPlace } from '@/components/in-place';
import { Button } from '@/components/ui/button';
import CompanyLayout from '@/layouts/CompanyLayout';
import type { DocumentsPanel } from '@/lib/folder-list';
import { type FolderTab, folderUrl, type Reason, type SeenFolder, tree, type TreeRow } from '@/lib/folders';

type Props = {
    folders: SeenFolder[];
    selected: string | null;
    tab: FolderTab;
    /** On the Documents tab. */
    documents: DocumentsPanel | null;
    /** The rest is on the Access and settings tab. */
    why: Reason[];
    access: AccessPanel | null;
    closed: ClosedFolder[];
    can_create_top_level: boolean;
};

/** The path above a Folder, as far up as the person can see. */
function above(folder: SeenFolder) {
    const cut = folder.path.lastIndexOf(' › ');
    return cut === -1 ? null : folder.path.slice(0, cut);
}

export default function Index({ folders, selected, tab, documents, why, access, closed, can_create_top_level }: Props) {
    const flash = usePage().flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;
    const rows = tree(folders);
    const current = rows.find((row) => row.id === selected) ?? null;
    const [creating, setCreating] = useState(false);

    return (
        <CompanyLayout>
            <Head title={current ? `${current.name} · Folders` : 'Folders'} />

            <div className="flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">Folders</h1>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        Each Document is filed in one Folder, and who can open a Folder can open what is in it.
                    </p>
                </div>
                {can_create_top_level && !creating && (
                    <div className="flex flex-wrap gap-2">
                        {current?.level === 'manage' && (
                            <Button variant="outline" asChild>
                                <Link href={`/imports/new?folder=${current.id}`}><FolderInput aria-hidden /> Import files</Link>
                            </Button>
                        )}
                        <Button onClick={() => setCreating(true)} aria-expanded={false} aria-controls="new-top-folder">
                            <FolderPlus aria-hidden /> New Folder
                        </Button>
                    </div>
                )}
            </div>

            <output aria-live="polite" className="block">
                {status && (
                    <p className="mt-6 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok">
                        <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden />
                        {status}
                    </p>
                )}
            </output>

            {creating && (
                <InPlace id="new-top-folder" title="New Folder" hint="A Folder at the top starts with no one on its list: only company admins can open it until you add people.">
                    <NameForm url="/folders" submitLabel="Create Folder" busyLabel="Creating…" onDone={() => setCreating(false)} />
                </InPlace>
            )}

            {current === null ? (
                <section className="mt-8 max-w-prose rounded-lg border bg-card p-6">
                    <h2 className="text-base font-semibold">No Folders you can open yet</h2>
                    <p className="mt-1 text-sm text-muted-foreground">
                        Folders hold your company’s filed Documents. Ask someone who manages a Folder, or a company admin, to give you access.
                    </p>
                </section>
            ) : (
                <div className="mt-8 grid items-start gap-4 lg:grid-cols-[17rem_minmax(0,1fr)] lg:gap-6">
                    <FolderTree key={`${current.id} ${tab}`} rows={rows} current={current} tab={tab} closed={closed.length} />
                    <section key={current.id} aria-labelledby="folder-title" className="min-w-0 rounded-lg border bg-card">
                        <FolderHead folder={current} tab={tab} />
                        {tab === 'documents'
                            ? documents && <FolderDocuments folder={current} panel={documents} />
                            : <FolderAccess folder={current} folders={folders} why={why} access={access} isAdmin={can_create_top_level} />}
                    </section>
                </div>
            )}

            {closed.length > 0 && (tab === 'access' || current === null) && <ClosedFolders closed={closed} />}
        </CompanyLayout>
    );
}

const TABS = [
    { tab: 'documents', label: 'Documents' },
    { tab: 'access', label: 'Access and settings' },
] as const satisfies readonly { tab: FolderTab; label: string }[];

function FolderHead({ folder, tab }: { folder: TreeRow; tab: FolderTab }) {
    const parentPath = above(folder);
    return (
        <div className="border-b px-5 pt-5 sm:px-6">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <h2 id="folder-title" className="text-lg font-semibold break-words">{folder.name}</h2>
                {folder.restricted && (
                    <span className="inline-flex items-center gap-1 rounded-full bg-muted px-2 py-0.5 text-xs font-medium">
                        <Lock className="size-3" aria-hidden /> Restricted
                    </span>
                )}
                {folder.confidential && (
                    <span className="inline-flex items-center gap-1 rounded-full bg-muted px-2 py-0.5 text-xs font-medium">
                        <KeyRound className="size-3" aria-hidden /> Confidential
                    </span>
                )}
            </div>
            {parentPath && <p className="mt-0.5 text-sm text-muted-foreground">In {parentPath}</p>}
            {/* Two addresses, so these are links and not a tab widget. */}
            <nav aria-label={`Parts of ${folder.name}`} className="mt-3 -mb-px flex gap-5">
                {TABS.map((each) => (
                    <Link key={each.tab} href={folderUrl(folder.id, each.tab)} preserveScroll preserveState
                        aria-current={each.tab === tab ? 'page' : undefined}
                        className={cn('rounded-t-sm border-b-2 py-2 text-sm font-medium transition-colors focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring',
                            each.tab === tab ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground')}>
                        {each.label}
                    </Link>
                ))}
            </nav>
        </div>
    );
}

function FolderTree({ rows, current, tab, closed }: { rows: TreeRow[]; current: TreeRow; tab: FolderTab; closed: number }) {
    const [open, setOpen] = useState(false);
    return (
        <div>
            <Button variant="outline" className="w-full justify-between lg:hidden" aria-expanded={open} aria-controls="folder-tree" onClick={() => setOpen((now) => !now)}>
                <span className="flex min-w-0 items-center gap-2">
                    <Folder className="text-muted-foreground" aria-hidden /> Folders
                </span>
                <ChevronDown className={cn('transition-transform motion-reduce:transition-none', open && 'rotate-180')} aria-hidden />
            </Button>
            <nav id="folder-tree" aria-label="Folders" className={cn('rounded-lg border bg-card py-2 max-lg:mt-2 lg:block', !open && 'hidden')}>
                <ul>
                    {rows.map((row) => {
                        const Icon = row.confidential ? FolderKey : row.restricted ? FolderLock : Folder;
                        const isCurrent = row.id === current.id;
                        return (
                            <li key={row.id}>
                                <Link
                                    href={folderUrl(row.id, tab)}
                                    preserveScroll
                                    aria-current={isCurrent ? 'page' : undefined}
                                    className={`flex items-center gap-2 py-2 pr-4 text-sm transition-colors hover:bg-muted/60 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring ${isCurrent ? 'bg-muted font-medium' : ''}`}
                                    style={{ paddingInlineStart: `${1 + row.depth * 1.125}rem` }}
                                >
                                    <Icon className={`size-4 shrink-0 ${isCurrent ? 'text-primary' : 'text-muted-foreground'}`} aria-hidden />
                                    <span className="min-w-0 flex-1 truncate">
                                        {row.name}
                                        {row.depth > 0 && <span className="sr-only">, in {above(row)}</span>}
                                        {row.restricted && <span className="sr-only">, Restricted</span>}
                                        {row.confidential && <span className="sr-only">, Confidential</span>}
                                    </span>
                                    <span className="text-xs text-muted-foreground tabular-nums">
                                        {row.documents}
                                        <span className="sr-only"> {row.documents === 1 ? 'Document' : 'Documents'}</span>
                                    </span>
                                </Link>
                            </li>
                        );
                    })}
                </ul>
                {closed > 0 && tab === 'documents' && (
                    <p className="mt-2 border-t px-4 pt-3 pb-1 text-xs">
                        <Link href={`${folderUrl(current.id, 'access')}#closed-title`} className="font-medium text-primary underline-offset-4 hover:underline">
                            {closed === 1 ? '1 Confidential folder you can’t open' : `${closed} Confidential folders you can’t open`}
                        </Link>
                    </p>
                )}
            </nav>
        </div>
    );
}
