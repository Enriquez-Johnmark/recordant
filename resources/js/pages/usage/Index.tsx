// The Usage page (W7.2, D-207): what the company's files take in storage,
// and how many scanned pages we read for it each month. Admins only.
import { Head } from '@inertiajs/react';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatCount, formatMonth, formatSize } from '@/lib/format';

type Usage = { stored_bytes: number; waiting: number; months: { month: string; pages: number }[] };

export default function Index({ usage }: { usage: Usage }) {
    const { stored_bytes, waiting, months } = usage;
    return (
        <CompanyLayout>
            <Head title="Usage" />
            <h1 className="text-2xl font-semibold tracking-tight">Usage</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">What the whole company uses, in every Folder. Nothing here is limited.</p>

            <section aria-labelledby="storage" className="mt-6 max-w-3xl rounded-lg border bg-card p-5 sm:p-6">
                <h2 id="storage" className="text-base font-semibold">Storage</h2>
                <p className="mt-3 text-xl font-semibold tabular-nums">{formatSize(stored_bytes)}</p>
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                    Every Version of every Document, also what is in Trash. A file that is in two Documents counts once. Files that are still being checked are not in it.
                </p>
            </section>

            <section aria-labelledby="pages" className="mt-6 max-w-3xl rounded-lg border bg-card">
                <div className="p-5 sm:p-6">
                    <h2 id="pages" className="text-base font-semibold">Pages read from scans</h2>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        We read the text of scans and photos on our own servers, so that Search finds them. A page counts each time it is read. {waitingNow(waiting)}
                    </p>
                </div>
                <table className="w-full text-sm">
                    <thead>
                        <tr className="border-y bg-muted text-xs text-muted-foreground">
                            <th scope="col" className="px-5 py-2.5 text-left font-medium sm:px-6">Month</th>
                            <th scope="col" className="px-5 py-2.5 text-right font-medium sm:px-6">Pages</th>
                        </tr>
                    </thead>
                    <tbody className="divide-y">
                        {months.map(({ month, pages }, at) => (
                            <tr key={month}>
                                <th scope="row" className="px-5 py-2.5 text-left font-medium sm:px-6">{formatMonth(month)}{at === 0 && ', so far'}</th>
                                <td className="px-5 py-2.5 text-right tabular-nums sm:px-6">{formatCount(pages)}</td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </section>
        </CompanyLayout>
    );
}

function waitingNow(files: number) {
    if (files === 0) return 'No file is waiting now.';
    return files === 1 ? '1 file is waiting now.' : `${formatCount(files)} files are waiting now.`;
}
