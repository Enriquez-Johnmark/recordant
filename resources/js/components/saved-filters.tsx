// The saved filters above a Folder's list (W2.12, D-160): the built-in ones
// and the first few saved as buttons with what each finds here, the rest
// under "More", where people also rename, share and delete their own.
// Everything opens in place. Before one is shared, the page says that
// everyone in the company will see its name and what it looks for.

import { Link, router, useForm, usePage } from '@inertiajs/react';
import { cn } from 'cn';
import { Bookmark, ChevronDown, Users } from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { activeFilters, askedQuery, type DocumentsPanel, listUrl } from '@/lib/folder-list';
import { formatCount } from '@/lib/format';
import { audience, isButton, isSaved, type SavedFilter } from '@/lib/saved-filters';
import type { SharedProps } from '@/types';

const NEW = 'new';

export function SavedFilters({ folder, panel }: { folder: string; panel: DocumentsPanel }) {
    const { all, quick } = panel;
    const asked = askedQuery(panel.asked);
    const saved = quick.filter(isSaved);
    const [open, setOpen] = useState<'more' | 'save' | null>(null);
    const [seen, setSeen] = useState(asked);
    if (seen !== asked) {
        // Another filter was opened, so what was being saved is gone.
        setSeen(asked);
        if (open === 'save') setOpen(null);
    }
    const canSave = asked !== '' && !quick.some((filter) => filter.active);
    const listId = useId();
    const saveId = useId();
    // Where focus goes when the button that had it is gone.
    const bar = useRef<HTMLElement>(null);
    const toBar = () => bar.current?.focus();

    return (
        <div>
            <section ref={bar} tabIndex={-1} aria-label="Filters" className="flex flex-wrap items-center gap-2 rounded-md outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50">
                {/* On a phone they scroll sideways in their own box, so the list stays near the top;
                    positioned, so hidden text cannot escape it. */}
                <nav aria-label="Quick filters" className="relative -mx-5 -my-1 flex max-w-[calc(100%+2.5rem)] gap-2 overflow-x-auto px-5 py-1 sm:contents">
                    <Pill href={listUrl(folder, {})} current={activeFilters(panel).length === 0} count={all}>All</Pill>
                    {quick.filter(isButton).map((filter) => (
                        <Pill key={filter.id ?? filter.name} href={listUrl(folder, { ...filter.asked, page: null })} current={filter.active} count={filter.count}>
                            {filter.shared && <Users aria-hidden className="size-3.5 shrink-0" />}
                            <span className="truncate" title={filter.name}>{filter.name}</span>
                            {filter.shared && <span className="sr-only"> (shared)</span>}
                        </Pill>
                    ))}
                </nav>
                {saved.length > 0 && (
                    <Button
                        variant="ghost" size="sm" aria-expanded={open === 'more'} aria-controls={listId}
                        onClick={() => setOpen(open === 'more' ? null : 'more')}
                    >
                        More <ChevronDown aria-hidden className={cn('transition-transform motion-reduce:transition-none', open === 'more' && 'rotate-180')} />
                    </Button>
                )}
                {canSave && (
                    <Button
                        variant="ghost" size="sm" aria-expanded={open === 'save'} aria-controls={saveId}
                        onClick={() => setOpen(open === 'save' ? null : 'save')}
                    >
                        <Bookmark aria-hidden /> Save this filter
                    </Button>
                )}
            </section>
            {open === 'save' && canSave && (
                <section id={saveId} aria-label="Save this filter" className="mt-3 rounded-lg border p-4">
                    <SaveForm asked={asked} changeable={saved.filter((filter) => filter.can_change)} onDone={() => { setOpen(null); toBar(); }} />
                </section>
            )}
            {open === 'more' && saved.length > 0 && (
                <section id={listId} aria-label="Saved filters" className="mt-3">
                    <ul className="divide-y rounded-lg border">
                        {saved.map((filter) => <Row key={filter.id} filter={filter} folder={folder} onGone={toBar} />)}
                    </ul>
                </section>
            )}
        </div>
    );
}

function Pill({ href, current, count, children }: { href: string; current: boolean; count: number | null; children: ReactNode }) {
    return (
        <Link
            href={href}
            preserveState
            preserveScroll
            aria-current={current ? 'true' : undefined}
            className={cn(
                'inline-flex h-8 max-w-64 shrink-0 items-center gap-1.5 rounded-md border px-3 text-sm outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50',
                current ? 'border-primary bg-accent font-medium text-primary' : 'bg-card hover:bg-accent',
            )}
        >
            {children}
            {count !== null && (
                <span className={cn('tabular-nums', !current && 'text-muted-foreground')}>
                    {formatCount(count)}<span className="sr-only"> {count === 1 ? 'Document' : 'Documents'}</span>
                </span>
            )}
        </Link>
    );
}

/** Keep what the list asks for now, as a new filter or in place of one the person may change. */
function SaveForm({ asked, changeable, onDone }: { asked: string; changeable: SavedFilter[]; onDone: () => void }) {
    const id = useId();
    const name = useRef<HTMLInputElement>(null);
    const [as, setAs] = useState(NEW);
    const form = useForm({ name: '' });
    useEffect(() => name.current?.focus(), []);
    const replaced = changeable.find((filter) => filter.id === as);

    function submit(event: FormEvent) {
        event.preventDefault();
        const options = { preserveScroll: true, onSuccess: onDone };
        if (replaced) {
            form.transform((data) => ({ ...data, replace: true }));
            form.post(`/saved-filters/${replaced.id}?${asked}`, options);
        } else {
            form.transform((data) => data);
            form.post(`/saved-filters?${asked}`, options);
        }
    }

    return (
        <form onSubmit={submit} noValidate>
            <div className="grid gap-4 sm:grid-cols-2">
                {changeable.length > 0 && (
                    <div className="grid content-start gap-1.5">
                        <Label htmlFor={`${id}-as`}>Save as</Label>
                        <Select
                            value={as}
                            onValueChange={(value) => {
                                setAs(value);
                                form.clearErrors();
                                form.setData('name', changeable.find((filter) => filter.id === value)?.name ?? '');
                            }}
                        >
                            <SelectTrigger id={`${id}-as`} className="w-full"><SelectValue /></SelectTrigger>
                            <SelectContent>
                                <SelectItem value={NEW}>A new filter</SelectItem>
                                {changeable.map((filter) => <SelectItem key={filter.id} value={filter.id}>In place of “{filter.name}”</SelectItem>)}
                            </SelectContent>
                        </Select>
                    </div>
                )}
                <NameField id={`${id}-name`} input={name} form={form}>
                    {replaced?.shared
                        ? 'It is shared, so it changes for everyone in the company.'
                        : 'Only you can see it. You can share it under “More”.'}
                </NameField>
            </div>
            <div className="mt-4 flex gap-2">
                <Button type="submit" size="sm" disabled={form.processing}>{form.processing ? 'Saving…' : 'Save filter'}</Button>
                <Button type="button" variant="ghost" size="sm" onClick={onDone}>Cancel</Button>
            </div>
        </form>
    );
}

function NameField({ id, input, form, children }: {
    id: string;
    input: React.RefObject<HTMLInputElement | null>;
    form: { data: { name: string }; setData: (field: 'name', value: string) => void; errors: Partial<Record<'name', string>> };
    children?: ReactNode;
}) {
    return (
        <div className="grid content-start gap-1.5">
            <Label htmlFor={id}>Name</Label>
            <Input
                id={id} ref={input} value={form.data.name} maxLength={100} required autoComplete="off"
                aria-invalid={form.errors.name ? true : undefined} aria-describedby={`${id}-hint`}
                onChange={(event) => form.setData('name', event.target.value)}
            />
            <div id={`${id}-hint`}>
                {form.errors.name ? <FieldError message={form.errors.name} /> : <p className="text-xs text-muted-foreground">{children}</p>}
            </div>
        </div>
    );
}

function Row({ filter, folder, onGone }: { filter: SavedFilter; folder: string; onGone: () => void }) {
    const { auth } = usePage<SharedProps>().props;
    const [mode, setMode] = useState<'rename' | 'share' | 'delete' | null>(null);
    const actions = useRef<HTMLDivElement>(null);
    const done = () => {
        setMode(null);
        actions.current?.querySelector('button')?.focus();
    };
    const toggle = (next: 'rename' | 'share' | 'delete') => ({
        'aria-expanded': mode === next,
        onClick: () => setMode(mode === next ? null : next),
    });

    return (
        <li className="px-4 py-3">
            <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-1 sm:flex-nowrap">
                <div className="min-w-0">
                    {filter.outdated ? (
                        <p className="font-medium break-words">{filter.name}</p>
                    ) : (
                        <Link
                            href={listUrl(folder, { ...filter.asked, page: null })} preserveState preserveScroll aria-current={filter.active ? 'true' : undefined}
                            className="rounded-sm font-medium break-words text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-[3px] focus-visible:ring-ring/50"
                        >
                            {filter.name}
                        </Link>
                    )}
                    <p className="text-xs text-muted-foreground">{audience(filter)}</p>
                    {filter.outdated && (
                        <p className="mt-1 max-w-prose text-xs text-warn">
                            It looks for a Document type or detail the company no longer has, so it can’t be used.
                        </p>
                    )}
                </div>
                {filter.can_change && (
                    <div ref={actions} className="-ml-3 flex shrink-0 sm:ml-0">
                        <Button variant="ghost" size="sm" aria-label={`Rename ${filter.name}`} {...toggle('rename')}>Rename</Button>
                        <Button variant="ghost" size="sm" aria-label={`${filter.shared ? 'Stop sharing' : 'Share'} ${filter.name}`} {...toggle('share')}>
                            {filter.shared ? 'Stop sharing' : 'Share'}
                        </Button>
                        <Button variant="ghost" size="sm" aria-label={`Delete ${filter.name}`} {...toggle('delete')}>Delete</Button>
                    </div>
                )}
            </div>
            {mode === 'rename' && <RenameForm filter={filter} onDone={done} />}
            {mode === 'share' && (
                <Confirm
                    explanation={filter.shared
                        ? `Only ${filter.shared_by ?? 'you'} will see it from now on.`
                        : `Everyone in ${auth.company?.name ?? 'the company'} will see its name and what it looks for. Each person still finds only the Documents they can open.`}
                    action={filter.shared ? 'Stop sharing' : 'Share with everyone'}
                    busyAction={filter.shared ? 'Stopping…' : 'Sharing…'}
                    send={(options) => router.post(`/saved-filters/${filter.id}/shared`, { shared: filter.shared ? 'no' : 'yes' }, options)}
                    onDone={done}
                />
            )}
            {mode === 'delete' && (
                <Confirm
                    explanation={filter.shared
                        ? 'It goes for everyone in the company. No Document changes.'
                        : 'No Document changes.'}
                    action="Delete filter"
                    busyAction="Deleting…"
                    send={(options) => router.delete(`/saved-filters/${filter.id}`, { ...options, onSuccess: onGone })}
                    onDone={done}
                />
            )}
        </li>
    );
}

function RenameForm({ filter, onDone }: { filter: SavedFilter; onDone: () => void }) {
    const id = useId();
    const name = useRef<HTMLInputElement>(null);
    const form = useForm({ name: filter.name });
    useEffect(() => name.current?.select(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/saved-filters/${filter.id}`, { preserveScroll: true, onSuccess: onDone });
    }

    return (
        <form onSubmit={submit} noValidate className="mt-3 max-w-sm">
            <NameField id={id} input={name} form={form} />
            <div className="mt-2 flex gap-2">
                <Button type="submit" size="sm" disabled={form.processing}>{form.processing ? 'Saving…' : 'Save name'}</Button>
                <Button type="button" variant="ghost" size="sm" onClick={onDone}>Cancel</Button>
            </div>
        </form>
    );
}

function Confirm({ explanation, action, busyAction, send, onDone }: {
    explanation: string;
    action: string;
    busyAction: string;
    send: (options: {
        preserveScroll: boolean;
        onStart: () => void;
        onFinish: () => void;
        onSuccess: () => void;
        onError: (errors: Record<string, string>) => void;
    }) => void;
    onDone: () => void;
}) {
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string>();
    const confirm = useRef<HTMLButtonElement>(null);
    useEffect(() => confirm.current?.focus(), []);

    return (
        <div className="mt-3 max-w-prose">
            <p className="text-sm">{explanation}</p>
            <FieldError message={error} />
            <div className="mt-2 flex gap-2">
                <Button
                    ref={confirm} size="sm" variant="outline" disabled={busy}
                    onClick={() => send({
                        preserveScroll: true,
                        onStart: () => setBusy(true),
                        onFinish: () => setBusy(false),
                        onSuccess: onDone,
                        onError: (errors) => setError(Object.values(errors)[0]),
                    })}
                >
                    {busy ? busyAction : action}
                </Button>
                <Button size="sm" variant="ghost" onClick={onDone}>Cancel</Button>
            </div>
        </div>
    );
}
