import { Link } from '@inertiajs/react';
import type { LucideIcon } from 'lucide-react';
import { unreadLabel } from '@/lib/notifications';
import { currentSection } from '@/lib/sections';
import { cn } from '@/lib/utils';

/** `also`: other addresses whose pages belong to the section. `count`: how many things are there for the person, and `counted` what they are, "new" or "to file". */
export type Section = { label: string; href: string; icon: LucideIcon; also?: string | string[]; count?: number | undefined; counted?: string };

/**
 * The sidebar's sections (D-142). The current one is the signature touch: a
 * folder's index tab joining the page (D-139). In the phone panel it floats.
 */
export function SideNav({ label, sections, current, floating = false }: { label: string; sections: Section[]; current: string; floating?: boolean }) {
    const here = currentSection(sections, current);
    return (
        <nav aria-label={label} className={cn('flex flex-col gap-1 pl-3', floating && 'side-nav-floating')}>
            {sections.map(({ label: name, href, icon: Icon, count, counted }) => (
                <Link
                    key={href}
                    href={href}
                    className="side-tab"
                    aria-current={href === here ? 'page' : undefined}
                >
                    <Icon className="size-4 shrink-0" aria-hidden />
                    {name}
                    {!!count && (
                        <span className="ml-auto min-w-5 rounded-full bg-background px-1.5 text-center text-xs leading-5 font-semibold text-foreground tabular-nums">
                            {unreadLabel(count)}<span className="sr-only"> {counted}</span>
                        </span>
                    )}
                </Link>
            ))}
        </nav>
    );
}
