// The industry packs a company can switch on (W13.1, D-238): company admins
// only. What each adds is on its own page.
import { Head, Link } from '@inertiajs/react';
import { FlashStatus } from '@/components/flash-status';
import { StatusLabel } from '@/components/status-label';
import { TypeTabs } from '@/components/type-tabs';
import CompanyLayout from '@/layouts/CompanyLayout';
import type { Listed } from '@/lib/packs';

export default function Index({ packs }: { packs: Listed[] }) {
    return (
        <CompanyLayout>
            <Head title="Industry packs" />
            <h1 className="text-2xl font-semibold tracking-tight">Industry packs</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">Document types and Folders that companies like yours use. You see all that a pack adds before you switch it on, and what it added is yours to change.</p>
            <TypeTabs current="/packs" />
            <FlashStatus />
            {packs.length === 0 ? (
                <p className="mt-6 rounded-lg border bg-card p-5 text-sm text-muted-foreground">There are no packs yet. You can add your own Document types and Folders at any time.</p>
            ) : (
                <ul aria-label="Industry packs" className="mt-6 divide-y rounded-lg border bg-card">
                    {packs.map((pack) => (
                        <li key={pack.id} className="px-5 py-4 text-sm sm:px-6">
                            <p className="flex flex-wrap items-center gap-x-3 gap-y-1">
                                <Link href={`/packs/${pack.id}`} className="rounded-sm font-medium break-words underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{pack.name}</Link>
                                {pack.news ? <StatusLabel tone="warn">Something new</StatusLabel> : pack.on && <StatusLabel tone="ok">On</StatusLabel>}
                            </p>
                            <p className="mt-1.5 max-w-prose break-words whitespace-pre-line text-muted-foreground">{pack.about}</p>
                        </li>
                    ))}
                </ul>
            )}
        </CompanyLayout>
    );
}
