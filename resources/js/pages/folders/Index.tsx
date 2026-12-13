// The Folders page (W2.7, D-151): the Folders the person can open, as a tree,
// and the one chosen beside it. Someone who manages a Folder changes it in
// place (a Folder inside it, rename, move, delete) and chooses who can open
// it. Changes to who can open what ask for the password again when it was
// not typed in the last 10 minutes (W1.9): grants, Restricted, and moves.
import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { CircleCheck, Folder, FolderLock, FolderPlus, Lock, UserRound, Users } from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectGroup, SelectItem, SelectLabel, SelectTrigger, SelectValue } from '@/components/ui/select';
import CompanyLayout from '@/layouts/CompanyLayout';
import { type Level, LEVELS, levelLine, moveTargets, type SeenFolder, tree, type TreeRow } from '@/lib/folders';

type Grant = { id: string; grantee: string; kind: 'role' | 'person'; name: string; email: string | null; level: Level };
type Role = { id: string; name: string };
type Person = { id: number; name: string; email: string };
type AccessPanel = { list_id: string; list_name: string; grants: Grant[]; roles: Role[]; people: Person[] };

type Props = {
    folders: SeenFolder[];
    selected: string | null;
    access: AccessPanel | null;
    can_create_top_level: boolean;
};

const TOP = 'top';

function documentsLine(count: number) {
    if (count === 0) return 'No Documents filed here yet.';
    return count === 1 ? '1 Document filed here.' : `${count} Documents filed here.`;
}

/** The path above a Folder, as far up as the person can see. */
function above(folder: SeenFolder) {
    const cut = folder.path.lastIndexOf(' › ');
    return cut === -1 ? null : folder.path.slice(0, cut);
}

export default function Index({ folders, selected, access, can_create_top_level }: Props) {
    const flash = usePage().flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;
    const rows = tree(folders);
    const current = rows.find((row) => row.id === selected) ?? null;
    const [creating, setCreating] = useState(false);

    return (
        <CompanyLayout>
            <Head title="Folders" />

            <div className="flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">Folders</h1>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        Each Document is filed in one Folder, and who can open a Folder can open what is in it.
                    </p>
                </div>
                {can_create_top_level && !creating && (
                    <Button onClick={() => setCreating(true)} aria-expanded={false} aria-controls="new-top-folder">
                        <FolderPlus aria-hidden /> New Folder
                    </Button>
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

            {rows.length === 0 ? (
                <section className="mt-8 max-w-prose rounded-lg border bg-card p-6">
                    <h2 className="text-base font-semibold">No Folders you can open yet</h2>
                    <p className="mt-1 text-sm text-muted-foreground">
                        Folders hold your company’s filed Documents. Ask someone who manages a Folder, or a company admin, to give you access.
                    </p>
                </section>
            ) : (
                <div className="mt-8 grid items-start gap-6 lg:grid-cols-[17rem_minmax(0,1fr)]">
                    <FolderTree rows={rows} selected={current?.id ?? null} />
                    {current && <FolderDetail key={current.id} folder={current} folders={folders} access={access} isAdmin={can_create_top_level} />}
                </div>
            )}
        </CompanyLayout>
    );
}

function FolderTree({ rows, selected }: { rows: TreeRow[]; selected: string | null }) {
    return (
        <nav aria-label="Folders" className="rounded-lg border bg-card py-2">
            <ul>
                {rows.map((row) => {
                    const Icon = row.restricted ? FolderLock : Folder;
                    const isCurrent = row.id === selected;
                    return (
                        <li key={row.id}>
                            <Link
                                href={`/folders?folder=${row.id}`}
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
        </nav>
    );
}

type Mode = 'inside' | 'rename' | 'move' | 'delete' | null;

function FolderDetail({ folder, folders, access, isAdmin }: { folder: TreeRow; folders: SeenFolder[]; access: AccessPanel | null; isAdmin: boolean }) {
    const [mode, setMode] = useState<Mode>(null);
    const manages = folder.level === 'manage';
    const parentPath = above(folder);
    const toggle = (next: Mode) => setMode((now) => (now === next ? null : next));

    return (
        <section aria-labelledby="folder-title" className="min-w-0 rounded-lg border bg-card">
            <div className="p-5 sm:p-6">
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                    <h2 id="folder-title" className="text-lg font-semibold break-words">{folder.name}</h2>
                    {folder.restricted && (
                        <span className="inline-flex items-center gap-1 rounded-full bg-muted px-2 py-0.5 text-xs font-medium">
                            <Lock className="size-3" aria-hidden /> Restricted
                        </span>
                    )}
                </div>
                {parentPath && <p className="mt-0.5 text-sm text-muted-foreground">In {parentPath}</p>}
                <p className="mt-3 max-w-prose text-sm">{levelLine(folder.level)}</p>
                <p className="mt-1 text-sm text-muted-foreground">{documentsLine(folder.documents)}</p>

                {manages && (
                    <div className="mt-5 flex flex-wrap gap-2">
                        <Button variant="outline" size="sm" aria-expanded={mode === 'inside'} onClick={() => toggle('inside')}>
                            <FolderPlus aria-hidden /> New Folder inside
                        </Button>
                        <Button variant="outline" size="sm" aria-expanded={mode === 'rename'} onClick={() => toggle('rename')}>Rename</Button>
                        <Button variant="outline" size="sm" aria-expanded={mode === 'move'} onClick={() => toggle('move')}>Move</Button>
                        <Button variant="ghost" size="sm" aria-expanded={mode === 'delete'} onClick={() => toggle('delete')}>Delete</Button>
                    </div>
                )}

                {mode === 'inside' && (
                    <InPlace title={`New Folder in ${folder.name}`} hint={`It follows ${folder.name}: whoever can open ${folder.name} can open it, until you mark it Restricted.`}>
                        <NameForm url={`/folders/${folder.id}/folders`} submitLabel="Create Folder" busyLabel="Creating…" onDone={() => setMode(null)} />
                    </InPlace>
                )}
                {mode === 'rename' && (
                    <InPlace title={`Rename ${folder.name}`}>
                        <NameForm url={`/folders/${folder.id}/rename`} initial={folder.name} submitLabel="Rename" busyLabel="Renaming…" onDone={() => setMode(null)} />
                    </InPlace>
                )}
                {mode === 'move' && (
                    <InPlace title={`Move ${folder.name}`} hint="Moving a Folder can change who can open it and everything in it.">
                        <MoveForm folder={folder} folders={folders} isAdmin={isAdmin} onDone={() => setMode(null)} />
                    </InPlace>
                )}
                {mode === 'delete' && <DeleteFolder folder={folder} onCancel={() => setMode(null)} />}
            </div>

            {manages && access && <WhoCanOpen folder={folder} folders={folders} access={access} />}
        </section>
    );
}

/** A form that opens in place, above what it changes. */
function InPlace({ id, title, hint, children }: { id?: string; title: string; hint?: string; children: ReactNode }) {
    return (
        <section id={id} aria-label={title} className="mt-5 rounded-lg border bg-card p-5">
            <h3 className="text-base font-semibold">{title}</h3>
            {hint && <p className="mt-1 max-w-prose text-sm text-muted-foreground">{hint}</p>}
            <div className="mt-4">{children}</div>
        </section>
    );
}

function NameForm({ url, initial = '', submitLabel, busyLabel, onDone }: { url: string; initial?: string; submitLabel: string; busyLabel: string; onDone: () => void }) {
    const form = useForm({ name: initial });
    const input = useRef<HTMLInputElement>(null);

    useEffect(() => {
        input.current?.focus();
        input.current?.select();
    }, []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(url, { preserveScroll: true, onSuccess: onDone });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <div className="grid gap-1.5">
                <Label htmlFor="folder-name">Name</Label>
                <Input id="folder-name" ref={input} autoComplete="off" maxLength={120} value={form.data.name}
                    aria-invalid={form.errors.name ? true : undefined}
                    onChange={(e) => form.setData('name', e.target.value)} />
                <FieldError message={form.errors.name} />
            </div>
            <div className="flex gap-2">
                <Button type="submit" disabled={form.processing || form.data.name.trim() === ''}>{form.processing ? busyLabel : submitLabel}</Button>
                <Button type="button" variant="ghost" onClick={onDone}>Cancel</Button>
            </div>
        </form>
    );
}

function MoveForm({ folder, folders, isAdmin, onDone }: { folder: TreeRow; folders: SeenFolder[]; isAdmin: boolean; onDone: () => void }) {
    const targets = moveTargets(folders, folder);
    const canGoTop = isAdmin && folder.parent_id !== null;
    const form = useForm({ parent: '' });
    const reentry = useReentry();

    if (targets.length === 0 && !canGoTop) {
        return (
            <div className="grid gap-3">
                <p className="text-sm text-muted-foreground">There is no other Folder you manage to move it into.</p>
                <div><Button type="button" variant="ghost" onClick={onDone}>Close</Button></div>
            </div>
        );
    }

    function send() {
        form.transform((data) => ({ parent: data.parent === TOP ? '' : data.parent }));
        form.post(`/folders/${folder.id}/move`, {
            preserveScroll: true,
            onSuccess: onDone,
            onError: (errors) => reentry.askIfNeeded(errors, send),
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send();
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <div className="grid gap-1.5">
                <Label htmlFor="move-to">Move into</Label>
                <Select value={form.data.parent} onValueChange={(parent) => form.setData('parent', parent)}>
                    <SelectTrigger id="move-to" className="w-full" aria-invalid={form.errors.parent ? true : undefined}>
                        <SelectValue placeholder="Choose a Folder" />
                    </SelectTrigger>
                    <SelectContent>
                        {canGoTop && <SelectItem value={TOP}>The top (its own list of who can open it)</SelectItem>}
                        {targets.map((target) => <SelectItem key={target.id} value={target.id}>{target.path}</SelectItem>)}
                    </SelectContent>
                </Select>
                <FieldError message={form.errors.parent} />
            </div>
            <div className="flex gap-2">
                <Button type="submit" disabled={form.processing || form.data.parent === ''}>{form.processing ? 'Moving…' : 'Move Folder'}</Button>
                <Button type="button" variant="ghost" onClick={onDone}>Cancel</Button>
            </div>
            {reentry.dialog}
        </form>
    );
}

function DeleteFolder({ folder, onCancel }: { folder: TreeRow; onCancel: () => void }) {
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const confirm = useRef<HTMLButtonElement>(null);
    const empty = folder.documents === 0 && folder.children === 0;

    useEffect(() => confirm.current?.focus(), []);

    function remove() {
        setBusy(true);
        setProblem(null);
        router.delete(`/folders/${folder.id}`, {
            preserveScroll: true,
            onError: (errors) => setProblem(errors.folder ?? null),
            onFinish: () => setBusy(false),
        });
    }

    return (
        <fieldset className="mt-5 grid gap-3 rounded-lg border bg-card p-5">
            <legend className="sr-only">Delete {folder.name}?</legend>
            <p className="text-sm font-medium">Delete {folder.name}?</p>
            <p className="max-w-prose text-sm text-muted-foreground">
                {empty
                    ? 'It is empty. Deleting it cannot be undone, and its list of who can open it goes with it.'
                    : 'Only an empty Folder can be deleted. Move what is in it first.'}
            </p>
            <FieldError message={problem ?? undefined} />
            <div className="flex gap-2">
                <Button ref={confirm} variant="outline" size="sm" disabled={busy} onClick={remove}>{busy ? 'Deleting…' : 'Delete Folder'}</Button>
                <Button variant="ghost" size="sm" disabled={busy} onClick={onCancel}>Keep it</Button>
            </div>
        </fieldset>
    );
}

function WhoCanOpen({ folder, folders, access }: { folder: TreeRow; folders: SeenFolder[]; access: AccessPanel }) {
    const ownList = access.list_id === folder.id;

    return (
        <section aria-labelledby="access-title" className="border-t p-5 sm:p-6">
            <h3 id="access-title" className="text-base font-semibold">Who can open it</h3>
            {ownList ? (
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                    {!folder.restricted
                        ? 'This Folder has its own list. Folders inside it follow it unless they are Restricted.'
                        : 'This Folder is Restricted: it has its own list, and changes to the Folder above it do not reach it.'}{' '}
                    Company admins can open every Folder.
                </p>
            ) : (
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                    It follows <Link href={`/folders?folder=${access.list_id}`} className="font-medium text-primary underline-offset-4 hover:underline">{access.list_name}</Link>:
                    whoever can open {access.list_name} can open it, at the same level. Change access there, or mark this Folder Restricted to give it a list of its own.
                </p>
            )}

            {access.grants.length === 0 ? (
                <p className="mt-4 rounded-md border border-dashed px-4 py-3 text-sm text-muted-foreground">
                    No one is on the list yet, so only company admins can open it.
                </p>
            ) : (
                <ul className="mt-4 divide-y rounded-lg border">
                    {access.grants.map((grant) => <GrantRow key={grant.id} folder={folder} grant={grant} editable={ownList} />)}
                </ul>
            )}

            {ownList && <AddGrant folder={folder} access={access} />}
            <RestrictedSwitch folder={folder} folders={folders} access={access} />
        </section>
    );
}

function GrantRow({ folder, grant, editable }: { folder: TreeRow; grant: Grant; editable: boolean }) {
    const [confirming, setConfirming] = useState(false);
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const reentry = useReentry();
    const label = LEVELS.find((level) => level.value === grant.level)?.label ?? grant.level;
    const Icon = grant.kind === 'role' ? Users : UserRound;

    function change(level: string) {
        setBusy(true);
        setProblem(null);
        router.post(`/folders/${folder.id}/grants`, { grantee: grant.grantee, level }, {
            preserveScroll: true,
            onError: (errors) => reentry.askIfNeeded(errors, () => change(level)) || setProblem(errors.grantee ?? errors.level ?? null),
            onFinish: () => setBusy(false),
        });
    }

    function remove() {
        setBusy(true);
        router.delete(`/folders/${folder.id}/grants/${grant.id}`, {
            preserveScroll: true,
            onError: (errors) => reentry.askIfNeeded(errors, remove),
            onFinish: () => setBusy(false),
        });
    }

    return (
        <li className="grid gap-3 px-4 py-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center">
            <div className="flex min-w-0 items-start gap-3">
                <Icon className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden />
                <div className="min-w-0">
                    <div className="text-sm font-medium">{grant.name}</div>
                    <div className="text-xs break-all text-muted-foreground">{grant.kind === 'role' ? 'Everyone with this role' : grant.email}</div>
                </div>
            </div>
            {!editable ? (
                <span className="text-sm sm:text-right">{label}</span>
            ) : confirming ? (
                <fieldset className="grid gap-2 sm:justify-items-end">
                    <legend className="sr-only">Remove {grant.name} from the list?</legend>
                    <p className="text-xs text-muted-foreground">They lose access unless they have it another way.</p>
                    <div className="flex gap-2">
                        <Button variant="outline" size="sm" disabled={busy} onClick={remove}>{busy ? 'Removing…' : 'Remove access'}</Button>
                        <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirming(false)}>Keep it</Button>
                    </div>
                </fieldset>
            ) : (
                <div className="flex items-center gap-2">
                    <Select value={grant.level} onValueChange={change} disabled={busy}>
                        <SelectTrigger size="sm" className="w-36" aria-label={`Level for ${grant.name}`}>
                            <SelectValue />
                        </SelectTrigger>
                        <SelectContent>
                            {LEVELS.map((level) => <SelectItem key={level.value} value={level.value}>{level.label}</SelectItem>)}
                        </SelectContent>
                    </Select>
                    <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirming(true)}>
                        Remove<span className="sr-only"> {grant.name}</span>
                    </Button>
                </div>
            )}
            {problem && <div className="sm:col-span-2"><FieldError message={problem} /></div>}
            {reentry.dialog}
        </li>
    );
}

function AddGrant({ folder, access }: { folder: TreeRow; access: AccessPanel }) {
    const listed = new Set(access.grants.map((grant) => grant.grantee));
    const roles = access.roles.filter((role) => !listed.has(`role:${role.id}`));
    const people = access.people.filter((person) => !listed.has(`person:${person.id}`));
    const form = useForm({ grantee: '', level: 'view' });
    const reentry = useReentry();

    if (roles.length === 0 && people.length === 0) return null;

    function send() {
        form.post(`/folders/${folder.id}/grants`, {
            preserveScroll: true,
            onSuccess: () => form.reset(),
            onError: (errors) => reentry.askIfNeeded(errors, send),
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send();
    }

    return (
        <form onSubmit={submit} noValidate className="mt-5 grid gap-4 sm:grid-cols-[minmax(0,1fr)_10rem_auto] sm:items-start">
            <div className="grid gap-1.5">
                <Label htmlFor="grantee">Give access to</Label>
                <Select value={form.data.grantee} onValueChange={(grantee) => form.setData('grantee', grantee)}>
                    <SelectTrigger id="grantee" className="w-full" aria-invalid={form.errors.grantee ? true : undefined}>
                        <SelectValue placeholder="Choose a role or a person" />
                    </SelectTrigger>
                    <SelectContent>
                        {roles.length > 0 && (
                            <SelectGroup>
                                <SelectLabel>Roles</SelectLabel>
                                {roles.map((role) => <SelectItem key={role.id} value={`role:${role.id}`}>{role.name}</SelectItem>)}
                            </SelectGroup>
                        )}
                        {people.length > 0 && (
                            <SelectGroup>
                                <SelectLabel>People</SelectLabel>
                                {people.map((person) => <SelectItem key={person.id} value={`person:${person.id}`}>{person.name} ({person.email})</SelectItem>)}
                            </SelectGroup>
                        )}
                    </SelectContent>
                </Select>
                <FieldError message={form.errors.grantee} />
            </div>
            <div className="grid gap-1.5">
                <Label htmlFor="level">Level</Label>
                <Select value={form.data.level} onValueChange={(level) => form.setData('level', level)}>
                    <SelectTrigger id="level" className="w-full" aria-invalid={form.errors.level ? true : undefined}>
                        <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                        {LEVELS.map((level) => (
                            <SelectItem key={level.value} value={level.value}>{level.label}</SelectItem>
                        ))}
                    </SelectContent>
                </Select>
                <p className="text-xs text-muted-foreground">{LEVELS.find((level) => level.value === form.data.level)?.hint}</p>
                <FieldError message={form.errors.level} />
            </div>
            <div className="sm:pt-6">
                <Button type="submit" variant="outline" disabled={form.processing || form.data.grantee === ''}>
                    {form.processing ? 'Saving…' : 'Give access'}
                </Button>
            </div>
            {reentry.dialog}
        </form>
    );
}

function RestrictedSwitch({ folder, folders, access }: { folder: TreeRow; folders: SeenFolder[]; access: AccessPanel }) {
    const [confirming, setConfirming] = useState(false);
    const [busy, setBusy] = useState(false);
    const reentry = useReentry();
    const parent = folders.find((other) => other.id === folder.parent_id) ?? null;
    // A top-level Folder has its own list either way, and one whose parent
    // the person cannot see has nothing to follow that they could choose.
    if (parent === null) return null;

    const next = !folder.restricted;
    // Lifting a restriction hands the Folder to the list above: that takes
    // Manage there too (the server checks again).
    const canChange = next || parent.level === 'manage';
    const parentName = parent.name;

    function send() {
        setBusy(true);
        router.post(`/folders/${folder.id}/restricted`, { restricted: next ? 'yes' : 'no' }, {
            preserveScroll: true,
            onSuccess: () => setConfirming(false),
            onError: (errors) => reentry.askIfNeeded(errors, send),
            onFinish: () => setBusy(false),
        });
    }

    return (
        <div className="mt-6 border-t pt-5">
            <h4 className="text-sm font-semibold">Restricted</h4>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                {folder.restricted
                    ? `Only the people on its own list can open it, not everyone who can open ${parentName}.`
                    : `It follows ${access.list_name}. Mark it Restricted to give it its own list, starting as a copy of the one it follows.`}
            </p>
            {confirming ? (
                <fieldset className="mt-3 grid gap-2">
                    <legend className="sr-only">{next ? `Mark ${folder.name} Restricted?` : `Stop restricting ${folder.name}?`}</legend>
                    <p className="max-w-prose text-sm">
                        {next
                            ? 'Changes to the Folder above will no longer reach it.'
                            : `Its own list is removed and it follows ${parentName} again. People only on its list lose access.`}
                    </p>
                    <div className="flex gap-2">
                        <Button variant="outline" size="sm" disabled={busy} onClick={send}>
                            {busy ? 'Saving…' : next ? 'Mark Restricted' : 'Stop restricting'}
                        </Button>
                        <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirming(false)}>Cancel</Button>
                    </div>
                </fieldset>
            ) : canChange ? (
                <Button className="mt-3" variant="outline" size="sm" onClick={() => setConfirming(true)}>
                    {folder.restricted ? 'Stop restricting' : 'Mark Restricted'}
                </Button>
            ) : (
                <p className="mt-2 text-xs text-muted-foreground">Only someone who manages {parentName} can stop restricting it.</p>
            )}
            {reentry.dialog}
        </div>
    );
}
