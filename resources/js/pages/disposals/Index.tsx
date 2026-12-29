// Disposals (W11.3, D-237), beside Trash, for a company's admins: those that
// wait for a second admin, and those that are done, each with its
// certificate. The page always says that only those of Folders one manages
// are listed, whether there are others or not (D-056).
import { Head, Link } from '@inertiajs/react';
import { FlashStatus } from '@/components/flash-status';
import { ListPages } from '@/components/record-list';
import { TrashTabs } from '@/components/trash-tabs';
import CompanyLayout from '@/layouts/CompanyLayout';
import { decidedLine, documents, type Listed, preparedLine, type Summary } from '@/lib/disposals';

export default function Index({ shown }: { shown: Listed }) {
    const { prepared, done, page, per_page: perPage, total } = shown;
    return (
        <CompanyLayout>
            <Head title="Disposals" />
            <h1 tabIndex={-1} className="text-2xl font-semibold tracking-tight outline-none">Trash</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                What is past its retention, deleted for good with a certificate. One admin prepares it from <Link href="/retention" className="text-foreground underline underline-offset-4">Retention</Link>, another approves it. Only disposals of Folders you manage are listed.
            </p>
            <TrashTabs current="/disposals" />
            <FlashStatus />

            <Part id="waiting" title="Waiting for approval" none="None is waiting." disposals={prepared} />
            <Part id="done" title="Done" none="Nothing has been disposed of yet." disposals={done}>
                <ListPages page={page} perPage={perPage} shown={done.length} total={total} url={(to) => (to > 1 ? `/disposals?page=${to}` : '/disposals')} />
            </Part>
        </CompanyLayout>
    );
}

function Part({ id, title, none, disposals, children }: { id: string; title: string; none: string; disposals: Summary[]; children?: React.ReactNode }) {
    return (
        <section aria-labelledby={id} className="mt-6 rounded-lg border bg-card">
            <h2 id={id} className="border-b px-5 py-4 text-base font-semibold sm:px-6">{title}</h2>
            {disposals.length === 0
                ? <p className="px-5 py-4 text-sm text-muted-foreground sm:px-6">{none}</p>
                : (
                    <ul aria-labelledby={id} className="divide-y">
                        {disposals.map((one) => (
                            <li key={one.id} className="px-5 py-3.5 text-sm sm:px-6">
                                <Link href={`/disposals/${one.id}`} className="rounded-sm font-medium underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">
                                    {documents(one.documents)}<span className="sr-only">, {decidedLine(one) ?? preparedLine(one)}</span>
                                </Link>
                                <p className="mt-0.5 break-words text-muted-foreground">{preparedLine(one)}</p>
                                {one.decided_at !== null && <p className="break-words text-muted-foreground">{decidedLine(one)}</p>}
                            </li>
                        ))}
                    </ul>
                )}
            {children}
        </section>
    );
}
