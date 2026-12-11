import { Link, usePage } from '@inertiajs/react';
import { FileText, Folder, Inbox, Search, Settings, Users, Briefcase, LogOut } from 'lucide-react';
import type { ReactNode } from 'react';
import { Badge } from '@/components/ui/badge';
import { cn } from '@/lib/utils';
import type { SharedProps } from '@/types';

const nav = [
    { label: 'Inbox', href: '/inbox', icon: Inbox, ready: true },
    { label: 'Folders', href: '#', icon: Folder },
    { label: 'Search', href: '#', icon: Search },
    { label: 'Contacts', href: '#', icon: Users },
    { label: 'Projects', href: '#', icon: Briefcase },
    { label: 'Admin', href: '#', icon: Settings },
];

export default function AppLayout({ company, inboxCount, children }: { company: string; inboxCount: number; children: ReactNode }) {
    const page = usePage<SharedProps>();
    const { auth } = page.props;
    const current = page.url;

    return (
        <div className="flex min-h-screen bg-muted/40">
            <aside className="flex w-56 shrink-0 flex-col border-r bg-background">
                <div className="flex items-center gap-2 px-4 py-4 font-semibold">
                    <span className="flex size-7 items-center justify-center rounded-md bg-primary text-primary-foreground">
                        <FileText className="size-4" />
                    </span>
                    Recordant
                </div>
                <nav className="flex-1 space-y-0.5 px-2">
                    {nav.map(({ label, href, icon: Icon, ready }) =>
                        ready ? (
                            <Link key={label} href={href}
                                className={cn('flex items-center gap-2 rounded-md px-3 py-2 text-sm hover:bg-muted', current.startsWith(href) && 'bg-muted font-medium')}>
                                <Icon className="size-4" />
                                <span className="flex-1">{label}</span>
                                {label === 'Inbox' && inboxCount > 0 && <Badge>{inboxCount}</Badge>}
                            </Link>
                        ) : (
                            <span key={label} title="Not in the spike" className="flex cursor-not-allowed items-center gap-2 rounded-md px-3 py-2 text-sm text-muted-foreground/60">
                                <Icon className="size-4" />
                                {label}
                            </span>
                        ),
                    )}
                </nav>
                <div className="border-t p-3 text-sm">
                    <Link href="/account" className="block truncate font-medium underline-offset-4 hover:underline">{auth.user?.name}</Link>
                    <div className="truncate text-muted-foreground">{company}</div>
                    <Link href="/logout" method="post" as="button" className="mt-2 flex items-center gap-1.5 text-muted-foreground hover:text-foreground">
                        <LogOut className="size-3.5" /> Sign out
                    </Link>
                </div>
            </aside>
            <main className="min-w-0 flex-1">{children}</main>
        </div>
    );
}
