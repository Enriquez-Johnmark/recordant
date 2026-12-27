// The imports a company admin started (W15.4, D-220). Nobody else sees them.
import { Head, Link } from '@inertiajs/react';
import { ArrowLeft, FolderInput } from 'lucide-react';
import { Button } from '@/components/ui/button';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatTime } from '@/lib/format';
import { filesOf, importState, type Listed } from '@/lib/imports';

export default function Index({ imports }: { imports: Listed[] }) {
    return (
        <CompanyLayout>
            <Head title="Imports" />
            <Link href="/folders" className="inline-flex items-center gap-x-1 rounded-sm text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
                <ArrowLeft className="size-3.5 shrink-0" aria-hidden /><span className="sr-only">Back to </span>Folders
            </Link>
            <div className="mt-2 flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">Imports</h1>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">Only you see the imports you start. Each one’s report stays here for 90 days after it is done.</p>
                </div>
                <Button asChild><Link href="/imports/new"><FolderInput aria-hidden /> Import files</Link></Button>
            </div>
            {imports.length === 0 ? (
                <p className="mt-8 max-w-prose rounded-lg border bg-card p-6 text-sm text-muted-foreground">You haven’t imported anything yet.</p>
            ) : (
                <ul className="mt-8 divide-y rounded-lg border bg-card">
                    {imports.map((one) => (
                        <li key={one.id} className="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 px-5 py-4 text-sm sm:px-6">
                            <div className="min-w-0">
                                <Link href={`/imports/${one.id}`} className="font-medium underline-offset-4 hover:underline">{formatTime(one.started_at)}</Link>
                                <p className="mt-0.5 text-muted-foreground [overflow-wrap:anywhere]">{filesOf(one.files)}{one.folder_name && ` into ${one.folder_name}`}</p>
                            </div>
                            <p>{importState(one)}</p>
                        </li>
                    ))}
                </ul>
            )}
        </CompanyLayout>
    );
}
