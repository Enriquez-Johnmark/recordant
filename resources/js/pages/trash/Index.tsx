// The Trash page (W2.10, D-155): the Documents and single Versions the person
// may restore, latest first. Whoever manages a Folder can search in it by the
// words of details and files (W9.3); the form is posted, so what they type is
// in no address (D-067). Restoring happens at once. Deleting permanently
// is for company admins, one item at a time, in a dialog that needs a
// category and a reason and asks for the password again (W1.9). The empty
// page says the same whether Trash is empty or holds only what the person
// may not see (D-056). Items are moved here from the Document page (W2.13).
import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { CalendarClock, CircleCheck, Copy, Scissors, SearchIcon } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { useProjectWord } from '@/components/project-parts';
import { useReentry } from '@/components/reentry-dialog';
import { TrashTabs } from '@/components/trash-tabs';
import { Button, buttonVariants } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatDate } from '@/lib/format';
import { holdNames } from '@/lib/holds';
import { tooSoonLine } from '@/lib/retention';
import { elsewhereLine } from '@/lib/same-file';
import { DELETE_CATEGORIES, foundLine, itemName, itemUrl, type TrashedItem } from '@/lib/trash';

type Props = {
    items: TrashedItem[];
    can_search: boolean;
    /** The words looked for; none when everything is listed. */
    sought: string | null;
};

export default function Index({ items, can_search: canSearch, sought }: Props) {
    const flash = usePage().flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;

    return (
        <CompanyLayout>
            <Head title="Trash" />

            <h1 className="text-2xl font-semibold tracking-tight">Trash</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                Documents and Versions you can put back where they were. Nothing here is deleted until a company admin deletes it.
            </p>

            <TrashTabs current="/trash" />

            <output aria-live="polite" className="block">
                {status && (
                    <p className="mt-6 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok">
                        <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden />
                        {status}
                    </p>
                )}
            </output>

            {canSearch && (items.length > 0 || sought !== null) && <SearchTrash key={sought} sought={sought} found={items.length} />}

            {items.length === 0 && sought !== null ? (
                <section className="mt-6 max-w-prose rounded-lg border bg-card p-6">
                    <h2 className="text-base font-semibold">Nothing in Trash matches</h2>
                    <p className="mt-1 text-sm text-muted-foreground">Try fewer words, or only the beginning of a word. Only Folders you manage are searched.</p>
                </section>
            ) : items.length === 0 ? (
                <section className="mt-8 max-w-prose rounded-lg border bg-card p-6">
                    <h2 className="text-base font-semibold">Nothing here for you to restore</h2>
                    <p className="mt-1 text-sm text-muted-foreground">
                        Documents and Versions moved to Trash from Folders you manage are listed here, and so are Drafts you added yourself.
                    </p>
                </section>
            ) : (
                <div className={`relative overflow-x-auto rounded-lg border bg-card ${canSearch ? 'mt-6' : 'mt-8'}`}>
                    {/* On a phone the same rows, with their buttons in sight. */}
                    <ul aria-label="Items in Trash" className="divide-y md:hidden">
                        {items.map((item) => <ItemCard key={item.id} item={item} />)}
                    </ul>
                    <table className="hidden w-full min-w-[44rem] text-sm md:table">
                        <thead className="bg-muted text-left">
                            <tr className="border-b">
                                <th scope="col" className="h-10 px-4 font-medium text-muted-foreground">Item</th>
                                <th scope="col" className="h-10 px-4 font-medium text-muted-foreground">Folder</th>
                                <th scope="col" className="h-10 px-4 font-medium text-muted-foreground">Moved to Trash</th>
                                <th scope="col" className="h-10 px-4"><span className="sr-only">Actions</span></th>
                            </tr>
                        </thead>
                        <tbody>
                            {items.map((item) => <ItemRow key={item.id} item={item} />)}
                        </tbody>
                    </table>
                </div>
            )}
        </CompanyLayout>
    );
}

function SearchTrash({ sought, found }: { sought: string | null; found: number }) {
    const [text, setText] = useState(sought ?? '');
    const [busy, setBusy] = useState(false);

    function submit(event: FormEvent) {
        event.preventDefault();
        router.post('/trash', { text }, { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false) });
    }

    return (
        <search className="mt-8 block">
            <form onSubmit={submit} aria-busy={busy} className="flex max-w-2xl gap-2">
                <Label htmlFor="trash-text" className="sr-only">Words to look for in Trash</Label>
                <div className="relative min-w-0 grow">
                    <SearchIcon className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden />
                    <Input id="trash-text" type="search" autoComplete="off" maxLength={200} aria-describedby="trash-tip" className="bg-card pl-9" value={text} onChange={(event) => setText(event.target.value)} />
                </div>
                <Button type="submit" variant="outline">Search Trash</Button>
            </form>
            <p id="trash-tip" className="mt-2 max-w-prose text-xs text-muted-foreground">By a title or another detail, or the words in the files, in the Folders you manage.</p>
            <div aria-live="polite">
                {sought !== null && (
                    <p className="mt-4 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
                        <span className="min-w-0 break-words">{foundLine(found, sought)}</span>
                        <Link href="/trash" className={`${buttonVariants({ variant: 'link', size: 'sm' })} h-auto p-0`}>Show everything</Link>
                    </p>
                )}
            </div>
        </search>
    );
}

/** What it is, and what keeps it from being deleted. */
function What({ item }: { item: TrashedItem }) {
    return (
        <>
            <p className="font-medium break-words">{itemName(item)}</p>
            <p className="mt-0.5 text-xs text-muted-foreground">{item.kind === 'version' ? 'One Version' : 'Document, with its Versions'}</p>
            {item.holds.length > 0 && <p className="mt-0.5 text-xs break-words text-warn">On legal hold for {holdNames(item.holds)}, so it can’t be deleted</p>}
        </>
    );
}

function ItemRow({ item }: { item: TrashedItem }) {
    return (
        <tr className="border-b align-top last:border-0">
            <td className="px-4 py-3"><What item={item} /></td>
            <td className="px-4 py-3 break-words">{item.folder}</td>
            <td className="px-4 py-3">
                <p className="whitespace-nowrap tabular-nums">{formatDate(item.at)}</p>
                <p className="mt-0.5 text-xs text-muted-foreground">by {item.by ?? 'someone who has left'}</p>
            </td>
            <td className="px-4 py-2"><Actions item={item} className="justify-end" /></td>
        </tr>
    );
}

function ItemCard({ item }: { item: TrashedItem }) {
    return (
        <li className="grid gap-2 px-4 py-4 text-sm">
            <div className="min-w-0"><What item={item} /></div>
            <p className="break-words text-muted-foreground">
                {item.folder} · <span className="whitespace-nowrap tabular-nums">{formatDate(item.at)}</span> · {item.by ?? 'someone who has left'}
            </p>
            <Actions item={item} className="flex-wrap" />
        </li>
    );
}

function Actions({ item, className }: { item: TrashedItem; className: string }) {
    const [busy, setBusy] = useState(false);
    const [deleting, setDeleting] = useState(false);
    const name = itemName(item);

    function restore() {
        setBusy(true);
        router.post(`${itemUrl(item)}/restore`, {}, { preserveScroll: true, onFinish: () => setBusy(false) });
    }

    return (
        <>
            <div className={`flex gap-2 ${className}`}>
                <Button variant="outline" size="sm" disabled={busy} onClick={restore} aria-label={`Restore ${name}`}>
                    {busy ? 'Restoring…' : 'Restore'}
                </Button>
                {item.can_delete && item.holds.length === 0 && (
                    <Button variant="ghost" size="sm" disabled={busy} onClick={() => setDeleting(true)} aria-label={`Delete permanently: ${name}`}>
                        Delete permanently
                    </Button>
                )}
            </div>
            <DeleteDialog item={item} open={deleting} onOpenChange={setDeleting} />
        </>
    );
}

function DeleteDialog({ item, open, onOpenChange }: { item: TrashedItem; open: boolean; onOpenChange: (open: boolean) => void }) {
    // Kept here, outside the dialog's content, so the choice and the reason
    // survive while the password is asked for.
    const form = useForm({ category: '', reason: '' });
    const reentry = useReentry();
    const { one } = useProjectWord();
    const name = itemName(item);
    const id = `delete-${item.id}`;
    // One was placed since the page was opened (W11.2).
    const refusal = (form.errors as Record<string, string | undefined>).hold;

    function send() {
        form.delete(itemUrl(item), {
            preserveScroll: true,
            onError: (errors) => {
                // One dialog at a time: the password first, then this again.
                if (reentry.askIfNeeded(errors, send)) onOpenChange(false);
                else onOpenChange(true);
            },
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send();
    }

    function change(next: boolean) {
        if (form.processing) return;
        if (!next) {
            form.reset();
            form.clearErrors();
        }
        onOpenChange(next);
    }

    return (
        <>
            <Dialog open={open} onOpenChange={change}>
                <DialogContent showCloseButton={false} className="max-h-[calc(100dvh-2rem)] overflow-y-auto">
                    <form onSubmit={submit} noValidate className="grid gap-5">
                        <DialogHeader className="text-left">
                            <DialogTitle className="leading-snug break-words">Delete {name} permanently?</DialogTitle>
                            <DialogDescription>
                                {item.kind === 'version'
                                    ? 'This Version and its file are deleted. The Document and its other Versions stay.'
                                    : 'The Document, its details, and every Version with its file are deleted.'}
                            </DialogDescription>
                        </DialogHeader>
                        {refusal && <p role="alert" className="text-sm break-words text-destructive">{refusal}</p>}
                        {item.retention && (
                            <p className="flex items-start gap-2 rounded-md bg-warn-soft px-3 py-2 text-sm break-words"><CalendarClock className="mt-0.5 size-4 shrink-0 text-warn" aria-hidden /><span className="min-w-0">{tooSoonLine(item.retention, one)}</span></p>
                        )}
                        {item.elsewhere && (
                            <p className="flex items-start gap-2 rounded-md bg-warn-soft px-3 py-2 text-sm break-words"><Copy className="mt-0.5 size-4 shrink-0 text-warn" aria-hidden /><span className="min-w-0">{elsewhereLine(item.elsewhere)}</span></p>
                        )}
                        {item.scan_goes && (
                            <p className="flex items-start gap-2 rounded-md bg-warn-soft px-3 py-2 text-sm"><Scissors className="mt-0.5 size-4 shrink-0 text-warn" aria-hidden />This was split off a scan. The scan has the same pages, so it is deleted too.</p>
                        )}

                        <fieldset aria-describedby={form.errors.category ? `${id}-category-error` : undefined}>
                            <legend className="text-sm font-medium">Why is it deleted?</legend>
                            <div className="mt-2 grid gap-3">
                                {DELETE_CATEGORIES.map((category) => (
                                    <div key={category.value} className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-2.5">
                                        <input type="radio" id={`${id}-${category.value}`} name="category" value={category.value}
                                            checked={form.data.category === category.value}
                                            aria-describedby={`${id}-${category.value}-hint`}
                                            onChange={() => form.setData('category', category.value)}
                                            className="mt-0.5 size-4 accent-primary outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50" />
                                        <div>
                                            <Label htmlFor={`${id}-${category.value}`} className="leading-5">{category.label}</Label>
                                            <p id={`${id}-${category.value}-hint`} className="mt-0.5 text-xs text-muted-foreground">{category.hint}</p>
                                        </div>
                                    </div>
                                ))}
                            </div>
                            <div id={`${id}-category-error`}><FieldError message={form.errors.category} /></div>
                        </fieldset>

                        <div className="grid gap-1.5">
                            <Label htmlFor={`${id}-reason`}>Reason</Label>
                            <Textarea id={`${id}-reason`} rows={3} maxLength={1000} value={form.data.reason}
                                aria-invalid={form.errors.reason ? true : undefined}
                                aria-describedby={`${id}-reason-hint`}
                                onChange={(event) => form.setData('reason', event.target.value)} />
                            <div id={`${id}-reason-hint`}>
                                {form.errors.reason ? (
                                    <FieldError message={form.errors.reason} />
                                ) : (
                                    <p className="text-xs text-muted-foreground">
                                        {form.data.category === 'erasure'
                                            ? 'The Activity log keeps it, so leave the person’s name out.'
                                            : 'The Activity log keeps it.'}
                                    </p>
                                )}
                            </div>
                        </div>

                        <DialogFooter>
                            <Button type="button" variant="ghost" disabled={form.processing} onClick={() => change(false)}>Cancel</Button>
                            <Button type="submit" variant="destructive" disabled={form.processing || form.data.category === '' || form.data.reason.trim() === ''}>
                                {form.processing ? 'Deleting…' : 'Delete permanently'}
                            </Button>
                        </DialogFooter>
                    </form>
                </DialogContent>
            </Dialog>
            {reentry.dialog}
        </>
    );
}
