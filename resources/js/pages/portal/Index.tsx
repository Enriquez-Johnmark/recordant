// The companies whose portal someone has (W12.2, D-250), when there is not
// exactly one.
import { Head, Link } from '@inertiajs/react';
import { ChevronRight } from 'lucide-react';
import PortalLayout from '@/layouts/PortalLayout';
import type { Company } from '@/types';

export default function Index({ companies }: { companies: Company[] }) {
    return (
        <PortalLayout>
            <Head title="Client portals" />
            <h1 className="text-2xl font-semibold tracking-tight">Client portals</h1>
            {companies.length === 0 ? (
                <p className="mt-2 max-w-prose text-sm text-muted-foreground">No company has opened its client portal to you. If you had access before, ask the person you deal with there.</p>
            ) : (
                <>
                    <p className="mt-1 text-sm text-muted-foreground">Choose the company whose documents you want to see.</p>
                    <ul className="mt-6 max-w-2xl divide-y rounded-lg border bg-card">
                        {companies.map(({ id, name }) => (
                            <li key={id}>
                                <Link href={`/portal/${id}`} className="flex min-h-12 items-center justify-between gap-3 px-5 py-3 text-sm font-medium outline-none hover:bg-muted/50 focus-visible:ring-[3px] focus-visible:ring-ring/50">
                                    <span className="min-w-0 break-words">{name}</span>
                                    <ChevronRight className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                                </Link>
                            </li>
                        ))}
                    </ul>
                </>
            )}
        </PortalLayout>
    );
}
