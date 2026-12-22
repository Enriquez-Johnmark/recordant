import { Link } from '@inertiajs/react';
import type { LucideIcon } from 'lucide-react';
import { cn } from '@/lib/utils';

/** `also`: another address whose pages belong to the section. */
export type Section = { label: string; href: string; icon: LucideIcon; also?: string };

const isWithin = (current: string, href: string) => current === href || current.startsWith(`${href}/`) || current.startsWith(`${href}?`);

/**
 * The sidebar's sections (D-142). The current one is the signature touch: a
 * folder's index tab joining the page (D-139). In the phone panel it floats.
 */
export function SideNav({ label, sections, current, floating = false }: { label: string; sections: Section[]; current: string; floating?: boolean }) {
    return (
        <nav aria-label={label} className={cn('flex flex-col gap-1 pl-3', floating && 'side-nav-floating')}>
            {sections.map(({ label: name, href, icon: Icon, also }) => (
                <Link
                    key={href}
                    href={href}
                    className="side-tab"
                    aria-current={isWithin(current, href) || (also !== undefined && isWithin(current, also)) ? 'page' : undefined}
                >
                    <Icon className="size-4 shrink-0" aria-hidden />
                    {name}
                </Link>
            ))}
        </nav>
    );
}
