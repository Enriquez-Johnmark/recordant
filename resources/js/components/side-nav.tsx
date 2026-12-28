import { Link } from '@inertiajs/react';
import type { LucideIcon } from 'lucide-react';
import { unreadLabel } from '@/lib/notifications';
import { currentSection } from '@/lib/sections';
import { cn } from '@/lib/utils';

/** `also`: other addresses whose pages belong to the section. `unread`: how many new things are there. */
export type Section = { label: string; href: string; icon: LucideIcon; also?: string | string[]; unread?: number | undefined };

/**
 * The sidebar's sections (D-142). The current one is the signature touch: a
 * folder's index tab joining the page (D-139). In the phone panel it floats.
 */
export function SideNav({ label, sections, current, floating = false }: { label: string; sections: Section[]; current: string; floating?: boolean }) {
    const here = currentSection(sections, current);
    return (
        <nav aria-label={label} className={cn('flex flex-col gap-1 pl-3', floating && 'side-nav-floating')}>
            {sections.map(({ label: name, href, icon: Icon, unread }) => (
                <Link
                    key={href}
                    href={href}
                    className="side-tab"
                    aria-current={href === here ? 'page' : undefined}
                >
                    <Icon className="size-4 shrink-0" aria-hidden />
                    {name}
                    {!!unread && (
                        <span className="ml-auto min-w-5 rounded-full bg-background px-1.5 text-center text-xs leading-5 font-semibold text-foreground tabular-nums">
                            {unreadLabel(unread)}<span className="sr-only"> new</span>
                        </span>
                    )}
                </Link>
            ))}
        </nav>
    );
}
