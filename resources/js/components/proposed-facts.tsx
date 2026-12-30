// The Facts AI proposes from this Document's Official Version (W14.14,
// W14.15, D-263). A person looks at the page each one comes from, and then
// records it, with whatever they change, or refuses it.
import { router } from '@inertiajs/react';
import { Sparkles } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { useAsking } from '@/lib/asking';
import { effectLine, type FactProposal, type ProposedFacts as Proposed, whyNoFacts } from '@/lib/fact-proposals';
import { periodLine, valueLine } from '@/lib/facts';

type Props = {
    document: string;
    proposed: Proposed;
    /** The proposal whose form is open. */
    open: string | null;
    onCheck: (id: string) => void;
    onPage: (page: number) => void;
    form: ReactNode;
};

export function ProposedFacts({ document, proposed, open, onCheck, onPage, form }: Props) {
    const { proposals, state, why, whole, can_ask: canAsk } = proposed;
    const [sending, setSending] = useState(false);
    const [problem, setProblem] = useState<string>();
    const waiting = state === 'waiting' && !canAsk;
    // Only whoever waited is told that nothing came.
    const [waited, setWaited] = useState(waiting);
    if (waiting && !waited) setWaited(true);
    const { start, stop } = useAsking(3000, ['proposed']);
    useEffect(() => {
        if (!waiting) return undefined;
        start();
        return stop;
    }, [waiting, start, stop]);

    const send = (url: string) => router.post(url, {}, {
        preserveScroll: true,
        onStart: () => setSending(true),
        onFinish: () => setSending(false),
        onError: (errors) => setProblem(Object.values(errors)[0]),
        onSuccess: () => setProblem(undefined),
    });

    const nothing = state === 'ready' && proposals.length === 0;
    if (nothing && !waited && !canAsk && !problem) return null;
    return (
        <section aria-labelledby="proposed-facts" className="mt-4 rounded-md border bg-muted/60 p-3">
            <h3 id="proposed-facts" className="flex items-center gap-2 text-sm font-semibold"><Sparkles className="size-4 shrink-0 text-muted-foreground" aria-hidden /> Proposed by AI</h3>
            <output className="mt-1 block text-xs text-foreground/80">
                {waiting && 'The AI is looking for Facts on the pages.'}
                {!waiting && proposals.length > 0 && 'None of these is a Fact yet. AI can be wrong, so look at the page first.'}
                {nothing && !canAsk && 'The AI found nothing to record.'}
                {state === 'failed' && proposals.length === 0 && whyNoFacts(why)}
                {canAsk && state !== 'failed' && proposals.length === 0 && 'AI can look for the Facts this type usually says. The text of its pages is sent, and you check what it finds.'}
            </output>
            {proposals.length > 0 && (
                <ul aria-labelledby="proposed-facts" className="mt-2 divide-y">
                    {proposals.map((one) => (
                        <li key={one.id} className="py-3 text-sm first:pt-1 last:pb-0">
                            <Says proposal={one} />
                            <div className="mt-2 flex flex-wrap gap-1.5">
                                <Button size="sm" variant="outline" className="bg-card" aria-expanded={open === one.id} aria-label={`Check and record ${one.name}, ${valueLine(one)}`} onClick={() => onCheck(one.id)}>Check and record</Button>
                                <Button size="sm" variant="ghost" aria-label={`Show page ${one.page}, for ${one.name}`} onClick={() => onPage(one.page)}>Show page {one.page}</Button>
                                <Button size="sm" variant="ghost" disabled={sending} aria-label={`Refuse ${one.name}, ${valueLine(one)}`} onClick={() => send(`/documents/${document}/proposed-facts/${one.id}/refuse`)}>Refuse</Button>
                            </div>
                            {open === one.id && form}
                        </li>
                    ))}
                </ul>
            )}
            {!whole && proposals.length > 0 && <p className="mt-2 text-xs text-foreground/80">Only the first pages were sent, because the file is long.</p>}
            {canAsk && (
                <Button size="sm" variant="outline" className="mt-2 bg-card" disabled={sending} onClick={() => send(`/documents/${document}/read-facts`)}>{state === 'failed' ? 'Try again' : 'Look for Facts with AI'}</Button>
            )}
            {problem && <div className="mt-2"><FieldError message={problem} /></div>}
        </section>
    );
}

function Says({ proposal }: { proposal: FactProposal }) {
    const days = periodLine(proposal);
    const effect = effectLine(proposal.effect);
    return (
        <>
            <p className="text-xs break-words text-foreground/80">{proposal.about ? `${proposal.name}, ${proposal.about.name}` : proposal.name}</p>
            <p className="mt-0.5 font-medium break-words tabular-nums">{valueLine(proposal)}</p>
            {days && <p className="mt-0.5 text-xs text-foreground/80 tabular-nums">{days}</p>}
            {effect && <p className="mt-1 text-xs break-words text-foreground/80 tabular-nums">{effect}</p>}
        </>
    );
}
