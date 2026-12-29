import { Link } from '@inertiajs/react';
import { cn } from 'cn';

type Tab = { readonly href: string; readonly label: string };

/** Brings the open page's own tab into sight where the row is wider than the screen. */
function intoSight(tab: HTMLElement | null) {
    const row = tab?.parentElement;
    if (tab && row) row.scrollLeft = tab.offsetLeft - row.offsetLeft - (row.clientWidth - tab.offsetWidth) / 2;
}

/** Pages that belong together, each at its own address, as links in one row, which scrolls on a phone. */
export function PageTabs({ label, tabs, current }: { label: string; tabs: readonly Tab[]; current: string }) {
    return (
        <nav aria-label={label} className="mt-6 flex gap-5 overflow-x-auto shadow-[inset_0_-1px_0_var(--border)]">
            {tabs.map(({ href, label: name }) => (
                <Link key={href} ref={href === current ? intoSight : null} href={href} aria-current={href === current ? 'page' : undefined}
                    className={cn(
                        'shrink-0 border-b-2 py-2.5 text-sm font-medium whitespace-nowrap outline-none focus-visible:rounded-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset',
                        href === current ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground',
                    )}>
                    {name}
                </Link>
            ))}
        </nav>
    );
}
