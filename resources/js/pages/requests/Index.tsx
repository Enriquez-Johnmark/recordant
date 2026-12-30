// The Requests page (W10.3, D-231): what the person is asked for, and what
// they asked for. A file for one is attached on the page of its Contact or
// Project, which is where it belongs. Which Document filled one is said only
// while they can open it; without that it reads as any other that was filed.
// The Versions that wait for their approval come first (W10.1, D-233).
import { Head, Link } from '@inertiajs/react';
import { Paperclip } from 'lucide-react';
import { type ReactNode, useRef } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { useProjectWord } from '@/components/project-parts';
import { CancelRequest } from '@/components/record-needs';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import CompanyLayout from '@/layouts/CompanyLayout';
import type { ToCheck } from '@/lib/fact-proposals';
import { formatCount } from '@/lib/format';
import { approveLine, attachUrl, endedLine, type MyRequest, myLine, type ToApprove, wanted } from '@/lib/requests';

const link = 'rounded-sm text-primary underline underline-offset-4 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring';

export default function Index({ to_check: toCheck, to_approve: toApprove, to_do: toDo, asked }: { to_check: ToCheck[]; to_approve: ToApprove[]; to_do: MyRequest[]; asked: MyRequest[] }) {
    const { one: project } = useProjectWord();
    const heading = useRef<HTMLHeadingElement>(null);
    const row = (list: 'to_do' | 'asked') => (request: MyRequest) => <Row key={request.id} request={request} list={list} onCancelled={() => heading.current?.focus()} />;

    return (
        <CompanyLayout>
            <Head title="Requests" />
            <h1 ref={heading} tabIndex={-1} className="text-2xl font-semibold tracking-tight outline-none">Requests</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">What people ask one another for. Ask for a Document on the page of the Contact or {project} it is for.</p>
            <FlashStatus />

            {toApprove.length > 0 && (
                <Group id="to-approve" title="Waiting for your approval" empty="">
                    {toApprove.map((waits) => (
                        <li key={`${waits.document}:${waits.number}`} className="px-5 py-3.5 text-sm">
                            <p className="font-medium break-words"><Link href={`/documents/${waits.document}`} className={link}>{waits.title}</Link></p>
                            <p className="mt-0.5 break-words text-muted-foreground">{approveLine(waits)}</p>
                        </li>
                    ))}
                </Group>
            )}
            {toCheck.length > 0 && (
                <Group id="to-check" title="Facts to check" empty="">
                    {toCheck.map((one) => (
                        <li key={one.document} className="px-5 py-3.5 text-sm">
                            <p className="font-medium break-words"><Link href={`/documents/${one.document}`} className={link}>{one.title}</Link></p>
                            <p className="mt-0.5 break-words text-muted-foreground">{one.facts === 1 ? `1 Fact proposed by AI · ${one.type_name}` : `${formatCount(one.facts)} Facts proposed by AI · ${one.type_name}`}</p>
                        </li>
                    ))}
                </Group>
            )}
            <Group id="to-do" title="Asked of you" empty="Nobody asks you for a Document.">{toDo.map(row('to_do'))}</Group>
            <Group id="asked" title="You asked for" empty="You asked nobody for a Document.">{asked.map(row('asked'))}</Group>
        </CompanyLayout>
    );
}

function Group({ id, title, empty, children }: { id: string; title: string; empty: string; children: ReactNode[] }) {
    return (
        <section aria-labelledby={id} className="mt-6 max-w-3xl rounded-lg border bg-card">
            <h2 id={id} className="px-5 pt-5 text-base font-semibold">{title}</h2>
            {children.length > 0
                ? <ul aria-labelledby={id} className="mt-4 divide-y border-t">{children}</ul>
                : <p className="px-5 pt-1 pb-5 text-sm text-muted-foreground">{empty}</p>}
        </section>
    );
}

function Row({ request, list, onCancelled }: { request: MyRequest; list: 'to_do' | 'asked'; onCancelled: () => void }) {
    const what = wanted(request);
    const ended = endedLine(request);
    return (
        <li className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2 px-5 py-3.5 text-sm">
            <div className="min-w-0 basis-72 grow">
                <p className="font-medium break-words">{what}</p>
                <p className="mt-0.5 break-words text-muted-foreground">For <Link href={`/${request.to}s/${request.record}`} className={link}>{request.name}</Link> · {myLine(request, list)}</p>
                {ended && <p className="mt-0.5 break-words text-muted-foreground">{ended}{request.document && <>: <Link href={`/documents/${request.document.id}`} className={link}>{request.document.title}</Link></>}</p>}
            </div>
            <div className="flex flex-wrap items-center gap-2">
                {request.overdue && <StatusLabel tone="warn">Overdue</StatusLabel>}
                {request.state === 'filled' && <StatusLabel tone="ok">Filed</StatusLabel>}
                {request.state === 'cancelled' && <StatusLabel tone="neutral">Cancelled</StatusLabel>}
                {request.state === 'open' && list === 'to_do' && <Button asChild variant="outline" size="sm"><Link href={attachUrl(request)}><Paperclip aria-hidden /> Attach it<span className="sr-only"> ({what})</span></Link></Button>}
                {request.state === 'open' && <CancelRequest id={request.id} what={what} onCancelled={onCancelled} />}
            </div>
        </li>
    );
}
