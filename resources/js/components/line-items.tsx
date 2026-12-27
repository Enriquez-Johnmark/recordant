// The line items that were found on the pages of a Version (W14.5, D-218).
// They are a proposal: someone who can change the Document compares them with
// the file, and confirms them or refuses them. What was read wrong is refused
// and not corrected here. Someone with View gets only confirmed ones.
import { router, usePage } from '@inertiajs/react';
import { CircleCheck, Download, TriangleAlert } from 'lucide-react';
import { useState } from 'react';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { type FoundLines, offLine, sumLine } from '@/lib/findings';
import { cn } from '@/lib/utils';
import type { SharedProps } from '@/types';

export function LineItems({ document, found, canAnswer }: { document: string; found: FoundLines; canAnswer: boolean }) {
    const { auth } = usePage<SharedProps>().props;
    const [busy, setBusy] = useState(false);
    const [refusal, setRefusal] = useState<string | null>(null);
    // Refused ones are out of the way until someone wants them back.
    const [shown, setShown] = useState(false);
    const { version, state, by, lines } = found;
    const address = `/documents/${document}/versions/${version}/line-items`;
    const off = offLine(lines.off);

    function answer(said: 'confirmed' | 'refused') {
        setRefusal(null);
        router.post(address, { answer: said, found_in: found.found_in }, {
            preserveScroll: true,
            preserveState: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onSuccess: () => setShown(false),
            onError: (errors) => setRefusal(errors.lines ?? errors.answer ?? 'That didn’t work. Try again.'),
        });
    }

    return (
        <section aria-labelledby="lines-title" className="min-w-0 rounded-lg border bg-card p-5">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <h2 id="lines-title" className="text-base font-semibold">Line items</h2>
                {state === 'proposed' && <StatusLabel tone="warn">Not checked</StatusLabel>}
                {state === 'confirmed' && <StatusLabel tone="ok">Confirmed</StatusLabel>}
                {state === 'refused' && <StatusLabel tone="neutral">Refused</StatusLabel>}
            </div>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                Found on page {lines.page} of v{version}.{' '}
                {state === 'proposed' && 'Compare them with the file, then confirm or refuse them.'}
                {state !== 'proposed' && `${state === 'confirmed' ? 'Confirmed' : 'Refused'} by ${by ?? 'someone who has left'}.`}
            </p>

            {(state !== 'refused' || shown) && (
                <>
                    {/* Reached with the keyboard too, to scroll it. */}
                    {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex */}
                    <section aria-label="Lines found" tabIndex={0} className="relative mt-4 max-h-96 overflow-auto rounded-md border focus-visible:outline-2 focus-visible:outline-ring">
                        <table className="w-full text-sm">
                            <thead>
                                <tr className="border-b">
                                    <th scope="col" className="sticky top-0 bg-card px-3 py-2 text-left font-medium text-muted-foreground"><span className="sr-only">Line</span></th>
                                    {lines.columns.map((column, at) => (
                                        <th key={at} scope="col" className={cn('sticky top-0 bg-card px-3 py-2 font-medium', at === lines.amounts ? 'text-right' : 'text-left')}>{column}</th>
                                    ))}
                                </tr>
                            </thead>
                            <tbody className="divide-y">
                                {lines.rows.map((row, line) => (
                                    <tr key={line} className={cn('align-top', lines.off.includes(line) && 'bg-warn-soft')}>
                                        <th scope="row" className="px-3 py-2 text-left font-normal text-muted-foreground tabular-nums">
                                            <span className="inline-flex items-center gap-1">{line + 1}{lines.off.includes(line) && <TriangleAlert className="size-3.5 text-warn" aria-label="Check this line" />}</span>
                                        </th>
                                        {row.map((cell, at) => (
                                            <td key={at} className={cn('px-3 py-2 tabular-nums', at === lines.amounts ? 'text-right whitespace-nowrap' : cell.length > 20 ? 'min-w-48 break-words' : 'min-w-16 break-words')}>{cell}</td>
                                        ))}
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </section>
                    <ul className="mt-3 grid gap-1.5 text-sm">
                        <Note good={lines.adds_up}>{sumLine(lines)}</Note>
                        {off && <Note>{off}</Note>}
                        {lines.more && <Note>There may be more lines in the file than these.</Note>}
                    </ul>
                </>
            )}

            {refusal && <p role="alert" className="mt-3 text-sm text-destructive">{refusal}</p>}
            {(canAnswer || state === 'confirmed') && (
                <div className="mt-4 flex flex-wrap gap-2">
                    {canAnswer && state === 'refused' && !shown && <Button variant="outline" size="sm" onClick={() => setShown(true)}>Show them again</Button>}
                    {canAnswer && (state === 'proposed' || shown) && <Button size="sm" disabled={busy} onClick={() => answer('confirmed')}>Confirm lines</Button>}
                    {state === 'confirmed' && auth.can.download && (
                        <Button asChild variant="outline" size="sm"><a href={`${address}/download`} download><Download aria-hidden /> Download as CSV</a></Button>
                    )}
                    {canAnswer && state !== 'refused' && <Button variant="ghost" size="sm" disabled={busy} onClick={() => answer('refused')}>Refuse lines</Button>}
                </div>
            )}
        </section>
    );
}

function Note({ good = false, children }: { good?: boolean; children: string }) {
    const Icon = good ? CircleCheck : TriangleAlert;
    return <li className={cn('flex items-start gap-2', good ? 'text-ok' : 'text-warn')}><Icon className="mt-0.5 size-4 shrink-0" aria-hidden />{children}</li>;
}
