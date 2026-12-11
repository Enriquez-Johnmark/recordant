import { Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { type IndexTab, IndexTabs } from '@/components/index-tabs';
import type { SharedProps } from '@/types';

// The shell (D-139): a top bar in the shell colour, with the sections as index
// tabs joining the page. The person's name opens their Account page (D-141).
export default function ShellLayout({ subtitle, label, tabs, children }: { subtitle?: string; label: string; tabs: IndexTab[]; children: ReactNode }) {
    const page = usePage<SharedProps>();
    const { auth } = page.props;

    return (
        <div className="min-h-screen bg-background">
            <header className="bg-shell text-shell-foreground">
                <div className="mx-auto flex max-w-6xl flex-wrap items-end justify-between gap-x-8 px-4 pt-3 sm:px-6">
                    <div className="flex flex-wrap items-end gap-x-10 gap-y-3">
                        <div className="pb-3 leading-tight">
                            <div className="text-[15px] font-semibold tracking-tight text-white">Recordant</div>
                            {subtitle && <div className="text-xs">{subtitle}</div>}
                        </div>
                        <IndexTabs label={label} tabs={tabs} current={page.url} />
                    </div>
                    <div className="order-first flex w-full min-w-0 items-center justify-end gap-4 pb-2 text-sm sm:order-none sm:w-auto sm:pb-3">
                        <Link href="/account" className="shell-link truncate" aria-label={`Account of ${auth.user?.name ?? ''}`.trim()}>
                            {auth.user?.name}
                        </Link>
                        <Link href="/logout" method="post" as="button" className="shell-link">
                            Sign out
                        </Link>
                    </div>
                </div>
            </header>
            <main className="mx-auto max-w-6xl px-4 py-8 sm:px-6">{children}</main>
        </div>
    );
}
