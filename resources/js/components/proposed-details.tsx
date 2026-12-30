// What AI reads on the pages of an item, for whoever files it (W14.2,
// D-262). They ask for it with the button, look each one up on its page, and
// take it into the form or leave it. Nothing fills itself in.
import { router } from '@inertiajs/react';
import { Sparkles } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { useAsking } from '@/lib/asking';
import { formatAmount, formatDay, formatTin } from '@/lib/format';
import { foundNothing, type Proposed, type Reading, whyNothing } from '@/lib/proposals';

/** What of the form it can fill, and what is there now. */
export type Taken = {
    document_date: string;
    amount: { amount: string; currency: string };
    reference: string;
    /** None when the Document type has no place for the supplier's TIN. */
    tin: string | null;
    /** The Contact is linked, and one more Link fits. */
    linked: boolean;
    can_link: boolean;
};

type Props = {
    document: string;
    reading: Reading;
    taken: Taken;
    onDate: (day: string) => void;
    onAmount: (amount: { amount: string; currency: string }) => void;
    onReference: (reference: string) => void;
    onTin: (tin: string) => void;
    onContact: (contact: { id: string; name: string }) => void;
};

export function ProposedDetails({ document, reading, taken, onDate, onAmount, onReference, onTin, onContact }: Props) {
    const [sending, setSending] = useState(false);
    const [refused, setRefused] = useState<string>();
    const waiting = reading.state === 'waiting';
    const { start, stop } = useAsking(2000, ['reading']);
    useEffect(() => {
        if (!waiting) return undefined;
        start();
        return stop;
    }, [waiting, start, stop]);

    function ask() {
        router.post(`/inbox/${document}/read-details`, {}, {
            preserveScroll: true,
            preserveState: true,
            only: ['reading', 'errors'],
            onStart: () => setSending(true),
            onFinish: () => setSending(false),
            onError: (errors) => setRefused(Object.values(errors)[0]),
            onSuccess: () => setRefused(undefined),
        });
    }

    const { found } = reading;
    return (
        <section aria-labelledby="ai-details" className="rounded-md border bg-muted/60 p-3">
            <h4 id="ai-details" className="flex items-center gap-2 text-sm font-semibold"><Sparkles className="size-4 shrink-0 text-muted-foreground" aria-hidden /> Details read by AI</h4>
            {/* Always there, so that what becomes of it is read aloud. */}
            <output className="mt-1 block text-xs text-foreground/80">
                {reading.state === 'can_ask' && 'The text of its pages is sent to the AI. You check what it finds.'}
                {waiting && 'The AI is reading the pages. You can go on in the meantime.'}
                {reading.state === 'failed' && whyNothing(reading.why)}
                {found && (foundNothing(found) ? 'The AI found none of these details on the pages.' : 'AI can be wrong. Look each one up on its page before you use it.')}
            </output>
            {found && !foundNothing(found) && (
                <ul aria-label="What AI read" className="mt-2 divide-y">
                    <Lines found={found} contact={reading.contact} taken={taken} onDate={onDate} onAmount={onAmount} onReference={onReference} onTin={onTin} onContact={onContact} />
                </ul>
            )}
            {!reading.whole && <p className="mt-2 text-xs text-foreground/80">Only the first pages were sent, because the file is long.</p>}
            {(reading.state === 'can_ask' || reading.state === 'failed') && (
                <Button type="button" size="sm" variant="outline" className="mt-2" disabled={sending} onClick={ask}>{reading.state === 'failed' ? 'Try again' : 'Read the details with AI'}</Button>
            )}
            {refused && <div className="mt-2"><FieldError message={refused} /></div>}
        </section>
    );
}

function Lines({ found, contact, taken, onDate, onAmount, onReference, onTin, onContact }: { found: Proposed; contact: Reading['contact'] } & Pick<Props, 'taken' | 'onDate' | 'onAmount' | 'onReference' | 'onTin' | 'onContact'>) {
    const { document_date: date, amount, reference, supplier, tin } = found;
    return (
        <>
            {date && <Line label="Document date" value={formatDay(date.value)} page={date.page} used={taken.document_date === date.value} onUse={() => onDate(date.value)} />}
            {amount && (
                <Line label="Amount" value={formatAmount(amount.value.amount, amount.value.currency)} page={amount.page}
                    used={taken.amount.amount === amount.value.amount && taken.amount.currency === amount.value.currency} onUse={() => onAmount(amount.value)} />
            )}
            {reference && <Line label="Reference no." value={reference.value} page={reference.page} used={taken.reference === reference.value} onUse={() => onReference(reference.value)} />}
            {supplier && <Line label="Supplier" value={supplier.value} page={supplier.page} />}
            {tin && (
                <Line label="TIN of the supplier" value={formatTin(tin.value)} page={tin.page} used={taken.tin === formatTin(tin.value)}
                    onUse={taken.tin === null ? undefined : () => onTin(formatTin(tin.value))} />
            )}
            {contact && (
                <li className="flex items-start justify-between gap-3 py-2">
                    <div className="min-w-0">
                        <p className="text-xs text-foreground/80">In your Contacts</p>
                        <p className="text-sm font-medium break-words">{contact.name}</p>
                        {taken.linked && <p className="text-xs text-foreground/80">Choose below how the Document belongs to it.</p>}
                    </div>
                    <Button type="button" size="sm" variant="outline" className="shrink-0" disabled={taken.linked || !taken.can_link} aria-label={taken.linked ? `Linked to ${contact.name}` : `Link to ${contact.name}`} onClick={() => onContact(contact)}>{taken.linked ? 'Linked' : 'Link'}</Button>
                </li>
            )}
        </>
    );
}

function Line({ label, value, page, used = false, onUse }: { label: string; value: ReactNode; page: number; used?: boolean; onUse?: (() => void) | undefined }) {
    return (
        <li className="flex items-start justify-between gap-3 py-2">
            <div className="min-w-0">
                <p className="text-xs text-foreground/80">{label} · page {page}</p>
                <p className="text-sm font-medium break-words">{value}</p>
            </div>
            {onUse && <Button type="button" size="sm" variant="outline" className="shrink-0" disabled={used} aria-label={used ? `In the form: ${label}` : `Use this: ${label}`} onClick={onUse}>{used ? 'In the form' : 'Use'}</Button>}
        </li>
    );
}
