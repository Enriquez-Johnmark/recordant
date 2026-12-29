// What is past its retention (W11.1, D-236), beside Trash, for a company's
// admins: the Documents of the Folders they manage, those over the longest
// first, and apart from them those that lack the day their rule counts from.
// The page says the same of other Folders whether there is anything in them
// or not (D-056). Nothing is deleted from here.
import { Head, Link } from '@inertiajs/react';
import { FlashStatus } from '@/components/flash-status';
import { InPlace, useOneOpen } from '@/components/in-place';
import { KeepLongerForm } from '@/components/keep-longer';
import { PageTabs } from '@/components/page-tabs';
import { useProjectWord } from '@/components/project-parts';
import { ListPages } from '@/components/record-list';
import { StatusLabel } from '@/components/status-label';
import { TrashTabs } from '@/components/trash-tabs';
import { Button } from '@/components/ui/button';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatDay } from '@/lib/format';
import { holdNames } from '@/lib/holds';
import { countedLine, missingLine, noneLine, type PastDocument, retentionUrl, type Shown, type Which } from '@/lib/retention';

const LISTS = (['over', 'no_day'] as const).map((which) => ({ href: retentionUrl({ which }), label: { over: 'Past retention', no_day: 'No day to count from' }[which] }));

const SAYS: Record<Which, string> = {
    over: 'These no longer have to be kept. Open one to look at it, and move it to Trash if it can go.',
    no_day: 'Their type has a retention rule, but the day it counts from is not recorded. Open one to fill it in.',
};

const heading = () => document.querySelector<HTMLElement>('main h1');

export default function Index({ shown }: { shown: Shown }) {
    const { which, lines, page, per_page: perPage, total, rules } = shown;
    const { open, toggle, close } = useOneOpen<string>(heading);
    const title = LISTS[which === 'over' ? 0 : 1]?.label;

    return (
        <CompanyLayout>
            <Head title="Past retention" />
            <h1 tabIndex={-1} className="text-2xl font-semibold tracking-tight outline-none">Trash</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                Documents whose retention is over, by the rule of their <Link href="/document-types" className="text-foreground underline underline-offset-4">Document type</Link>. Nothing is deleted by itself. Only Folders you manage are listed.
            </p>
            <TrashTabs current="/retention" />
            <FlashStatus />

            <section aria-labelledby="past-title" className="mt-6 rounded-lg border bg-card">
                <div className="px-5 pt-4 sm:px-6">
                    <h2 id="past-title" className="text-base font-semibold">{title}</h2>
                    <p className="mt-0.5 max-w-prose text-sm text-muted-foreground">{SAYS[which]}</p>
                    <PageTabs label="Which Documents" tabs={LISTS} current={retentionUrl({ which })} />
                </div>
                {lines.length === 0
                    ? <p className="px-5 py-4 text-sm text-muted-foreground sm:px-6">{noneLine(which, rules)}</p>
                    : (
                        <ul aria-label={title} className="divide-y">
                            {lines.map((line) => <Past key={line.id} line={line} open={open === line.id} onToggle={() => toggle(line.id)} onClose={close} />)}
                        </ul>
                    )}
                <ListPages page={page} perPage={perPage} shown={lines.length} total={total} url={(to) => retentionUrl({ which, page: to })} />
            </section>
        </CompanyLayout>
    );
}

function Past({ line, open, onToggle, onClose }: { line: PastDocument; open: boolean; onToggle: () => void; onClose: () => void }) {
    const { one } = useProjectWord();
    return (
        <li className="px-5 py-3.5 text-sm sm:px-6">
            <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-2">
                <div className="min-w-0 basis-72 grow">
                    <Link href={`/documents/${line.id}`} className="rounded-sm font-medium break-words underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{line.title}</Link>
                    <p className="mt-0.5 break-words text-muted-foreground">{line.type_name} · {line.folder}</p>
                    <p className="mt-1.5 break-words">{line.until === null ? missingLine(line.rule.from, one) : countedLine(line, one)}</p>
                    <p className="break-words text-muted-foreground">{line.rule.source}</p>
                    {line.longer !== null && <p className="mt-1.5 break-words whitespace-pre-line">Was kept longer: {line.longer}</p>}
                    {line.holds.length > 0 && <p className="mt-1.5 break-words text-warn">On legal hold for {holdNames(line.holds)}, so it can’t be deleted for good.</p>}
                </div>
                <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
                    {line.until !== null && <StatusLabel tone="neutral">{`Until ${formatDay(line.until)}`}</StatusLabel>}
                    <Button variant="outline" size="sm" aria-expanded={open} aria-label={`Keep longer: ${line.title}`} onClick={onToggle}>Keep longer</Button>
                </div>
            </div>
            {open && (
                <InPlace as="h3" title={`Keep ${line.title} longer`} onClose={onClose}>
                    <KeepLongerForm document={line.id} onClose={onClose} />
                </InPlace>
            )}
        </li>
    );
}
