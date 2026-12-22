import { Link } from '@inertiajs/react';
import { cn } from 'cn';

const TABS = [
    { href: '/people', label: 'People' },
    { href: '/roles', label: 'Roles' },
] as const;

/** People and the roles they have (W7.1), each at its own address, as links. */
export function PeopleTabs({ current }: { current: (typeof TABS)[number]['href'] }) {
    return (
        <nav aria-label="People and roles" className="mt-6 flex gap-5 border-b">
            {TABS.map(({ href, label }) => (
                <Link key={href} href={href} aria-current={href === current ? 'page' : undefined}
                    className={cn(
                        '-mb-px border-b-2 py-2.5 text-sm font-medium outline-none focus-visible:rounded-sm focus-visible:ring-2 focus-visible:ring-ring',
                        href === current ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground',
                    )}>
                    {label}
                </Link>
            ))}
        </nav>
    );
}
