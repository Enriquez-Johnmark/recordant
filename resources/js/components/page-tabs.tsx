import { Link } from '@inertiajs/react';
import { cn } from 'cn';

type Tab = { readonly href: string; readonly label: string };

/** Pages that belong together, each at its own address, as links. */
export function PageTabs({ label, tabs, current }: { label: string; tabs: readonly Tab[]; current: string }) {
    return (
        <nav aria-label={label} className="mt-6 flex gap-5 border-b">
            {tabs.map(({ href, label: name }) => (
                <Link key={href} href={href} aria-current={href === current ? 'page' : undefined}
                    className={cn(
                        '-mb-px border-b-2 py-2.5 text-sm font-medium outline-none focus-visible:rounded-sm focus-visible:ring-2 focus-visible:ring-ring',
                        href === current ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground',
                    )}>
                    {name}
                </Link>
            ))}
        </nav>
    );
}
