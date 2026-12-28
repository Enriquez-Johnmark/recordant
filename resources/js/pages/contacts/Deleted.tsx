// Deleted Contacts (W6.1, D-163), for company admins: the latest first, each
// to be restored at once, or erased for good when the person asks for it
// (W11.4, D-215).
import { Head, Link, router } from '@inertiajs/react';
import { ArrowLeft } from 'lucide-react';
import { useState } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import CompanyLayout from '@/layouts/CompanyLayout';
import { type ContactKind, kindLabel } from '@/lib/contacts';
import { formatDate } from '@/lib/format';

type DeletedContact = { id: string; name: string; kind: ContactKind; at: string; by: string | null };

export default function Deleted({ contacts }: { contacts: DeletedContact[] }) {
    return (
        <CompanyLayout>
            <Head title="Deleted Contacts" />
            <Link href="/contacts" className="inline-flex items-center gap-x-1 rounded-sm text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
                <ArrowLeft className="size-3.5 shrink-0" aria-hidden /><span className="sr-only">Back to </span>Contacts
            </Link>
            <h1 className="mt-2 text-2xl font-semibold tracking-tight">Deleted Contacts</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">They are in no other list. Restoring one puts it back as it was. Erase one for good when the person asks you to erase their data.</p>
            <FlashStatus />
            {contacts.length === 0 ? (
                <section className="mt-8 max-w-prose rounded-lg border bg-card p-6">
                    <h2 className="text-base font-semibold">No deleted Contacts</h2>
                    <p className="mt-1 text-sm text-muted-foreground">A Contact you delete from its page is listed here.</p>
                </section>
            ) : (
                <div className="relative mt-8 overflow-x-auto rounded-lg border bg-card">
                    <table className="w-full min-w-[36rem] text-sm">
                        <thead className="bg-muted text-left">
                            <tr className="border-b">
                                <th scope="col" className="h-10 px-4 font-medium text-muted-foreground">Contact</th>
                                <th scope="col" className="h-10 px-4 font-medium text-muted-foreground">Deleted</th>
                                <th scope="col" className="h-10 px-4"><span className="sr-only">Actions</span></th>
                            </tr>
                        </thead>
                        <tbody>{contacts.map((contact) => <Row key={contact.id} contact={contact} />)}</tbody>
                    </table>
                </div>
            )}
        </CompanyLayout>
    );
}

function Row({ contact }: { contact: DeletedContact }) {
    const [busy, setBusy] = useState(false);
    const [asking, setAsking] = useState(false);
    const [refusal, setRefusal] = useState<string | null>(null);
    const reentry = useReentry();

    function erase() {
        router.post(`/contacts/${contact.id}/erase`, {}, {
            preserveScroll: true,
            onStart: () => { setBusy(true); setRefusal(null); },
            onFinish: () => setBusy(false),
            // One dialog at a time: the password first, then this again.
            onError: (errors) => {
                const again = reentry.askIfNeeded(errors, erase);
                setAsking(!again);
                if (!again) setRefusal(errors.contact ?? 'It was not erased. Try again.');
            },
        });
    }

    return (
        <tr className="border-b align-top last:border-0">
            <td className="px-4 py-3">
                <p className="font-medium break-words">{contact.name}</p>
                <p className="mt-0.5 text-xs text-muted-foreground">{kindLabel(contact.kind)}</p>
            </td>
            <td className="px-4 py-3">
                <p className="whitespace-nowrap tabular-nums">{formatDate(contact.at)}</p>
                <p className="mt-0.5 text-xs text-muted-foreground">by {contact.by ?? 'someone who has left'}</p>
            </td>
            <td className="px-4 py-2 text-right whitespace-nowrap">
                <Button variant="outline" size="sm" disabled={busy} aria-label={`Restore ${contact.name}`}
                    onClick={() => router.post(`/contacts/${contact.id}/restore`, {}, { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false) })}>
                    Restore
                </Button>
                <Button variant="ghost" size="sm" className="ml-2" disabled={busy} aria-label={`Erase ${contact.name}`} onClick={() => setAsking(true)}>Erase</Button>
                <Dialog open={asking} onOpenChange={(open) => { if (!busy) setAsking(open); }}>
                    <DialogContent showCloseButton={false}>
                        <DialogHeader className="text-left">
                            <DialogTitle className="leading-snug break-words">Erase {contact.name} for good?</DialogTitle>
                            <DialogDescription>
                                Its name, details and people are gone, also from the Activity log, and it can’t be restored. Documents linked to it stay, and say “Erased Contact”.
                            </DialogDescription>
                        </DialogHeader>
                        {refusal && <p role="alert" className="text-sm whitespace-normal text-destructive">{refusal}</p>}
                        <DialogFooter>
                            <Button variant="ghost" disabled={busy} onClick={() => setAsking(false)}>Cancel</Button>
                            <Button variant="destructive" disabled={busy} onClick={erase}>{busy ? 'Erasing…' : 'Erase for good'}</Button>
                        </DialogFooter>
                    </DialogContent>
                </Dialog>
                {reentry.dialog}
            </td>
        </tr>
    );
}
