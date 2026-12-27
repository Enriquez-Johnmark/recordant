// The Trash page (W2.10, D-155): the Documents and single Versions the person
// may restore, latest first. Restoring happens at once. Deleting permanently
// is for company admins, one item at a time, in a dialog that needs a
// category and a reason and asks for the password again (W1.9). The empty
// page says the same whether Trash is empty or holds only what the person
// may not see (D-056). Items are moved here from the Document page (W2.13).
import { Head, router, useForm, usePage } from '@inertiajs/react';
import { CircleCheck, Copy } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatDate } from '@/lib/format';
import { elsewhereLine } from '@/lib/same-file';
import { DELETE_CATEGORIES, itemName, itemUrl, type TrashedItem } from '@/lib/trash';

export default function Index({ items }: { items: TrashedItem[] }) {
    const flash = usePage().flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;

    return (
        <CompanyLayout>
            <Head title="Trash" />

            <h1 className="text-2xl font-semibold tracking-tight">Trash</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                Documents and Versions you can put back where they were. Nothing here is deleted until a company admin deletes it.
            </p>

            <output aria-live="polite" className="block">
                {status && (
                    <p className="mt-6 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok">
                        <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden />
                        {status}
                    </p>
                )}
            </output>

            {items.length === 0 ? (
                <section className="mt-8 max-w-prose rounded-lg border bg-card p-6">
                    <h2 className="text-base font-semibold">Nothing here for you to restore</h2>
                    <p className="mt-1 text-sm text-muted-foreground">
                        Documents and Versions moved to Trash from Folders you manage are listed here, and so are Drafts you added yourself.
                    </p>
                </section>
            ) : (
                <div className="relative mt-8 overflow-x-auto rounded-lg border bg-card">
                    <table className="w-full min-w-[44rem] text-sm">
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

function ItemRow({ item }: { item: TrashedItem }) {
    const [busy, setBusy] = useState(false);
    const [deleting, setDeleting] = useState(false);
    const name = itemName(item);

    function restore() {
        setBusy(true);
        router.post(`${itemUrl(item)}/restore`, {}, { preserveScroll: true, onFinish: () => setBusy(false) });
    }

    return (
        <tr className="border-b align-top last:border-0">
            <td className="px-4 py-3">
                <p className="font-medium break-words">{name}</p>
                <p className="mt-0.5 text-xs text-muted-foreground">{item.kind === 'version' ? 'One Version' : 'Document, with its Versions'}</p>
            </td>
            <td className="px-4 py-3 break-words">{item.folder}</td>
            <td className="px-4 py-3">
                <p className="whitespace-nowrap tabular-nums">{formatDate(item.at)}</p>
                <p className="mt-0.5 text-xs text-muted-foreground">by {item.by ?? 'someone who has left'}</p>
            </td>
            <td className="px-4 py-2">
                <div className="flex justify-end gap-2">
                    <Button variant="outline" size="sm" disabled={busy} onClick={restore} aria-label={`Restore ${name}`}>
                        {busy ? 'Restoring…' : 'Restore'}
                    </Button>
                    {item.can_delete && (
                        <Button variant="ghost" size="sm" disabled={busy} onClick={() => setDeleting(true)} aria-label={`Delete permanently: ${name}`}>
                            Delete permanently
                        </Button>
                    )}
                </div>
                <DeleteDialog item={item} open={deleting} onOpenChange={setDeleting} />
            </td>
        </tr>
    );
}

function DeleteDialog({ item, open, onOpenChange }: { item: TrashedItem; open: boolean; onOpenChange: (open: boolean) => void }) {
    // Kept here, outside the dialog's content, so the choice and the reason
    // survive while the password is asked for.
    const form = useForm({ category: '', reason: '' });
    const reentry = useReentry();
    const name = itemName(item);
    const id = `delete-${item.id}`;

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
                        {item.elsewhere && (
                            <p className="flex items-start gap-2 rounded-md bg-warn-soft px-3 py-2 text-sm break-words"><Copy className="mt-0.5 size-4 shrink-0 text-warn" aria-hidden /><span className="min-w-0">{elsewhereLine(item.elsewhere)}</span></p>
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
