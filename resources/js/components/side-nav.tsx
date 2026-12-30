import { Link } from '@inertiajs/react';
import type { LucideIcon } from 'lucide-react';
import { useLayoutEffect, useRef } from 'react';
import { unreadLabel } from '@/lib/notifications';
import { currentSection } from '@/lib/sections';
import { cn } from '@/lib/utils';

/** `also`: other addresses whose pages belong to the section. `count`: how many things are there for the person, and `counted` what they are, "new" or "to file". */
export type Section = { label: string; href: string; icon: LucideIcon; also?: string | string[]; count?: number | undefined; counted?: string };

/**
 * The sidebar's sections (D-142). The current one is the signature touch: a
 * folder's index tab joining the page (D-139). In the phone panel it floats.
 * In a low window the sections alone scroll, so that the foot with Sign out
 * stays, and the current one is brought into view: each page draws them anew.
 */
export function SideNav({ label, sections, current, floating = false }: { label: string; sections: Section[]; current: string; floating?: boolean }) {
    const here = currentSection(sections, current);
    const nav = useRef<HTMLElement>(null);
    useLayoutEffect(() => {
        const tab = nav.current?.querySelector<HTMLElement>('[aria-current="page"]');
        if (!here || !nav.current || !tab) return;
        const [around, own] = [nav.current.getBoundingClientRect(), tab.getBoundingClientRect()];
        if (own.top < around.top || own.bottom > around.bottom) nav.current.scrollTop += own.top - around.top - (around.height - own.height) / 2;
    }, [here]);
    return (
        <nav ref={nav} aria-label={label} className={cn('side-nav flex min-h-0 flex-col gap-1 overflow-y-auto py-2 pl-3', floating && 'side-nav-floating')}>
            {sections.map(({ label: name, href, icon: Icon, count, counted }) => (
                <Link
                    key={href}
                    href={href}
                    className="side-tab shrink-0"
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
