// What the lists of Contacts and Projects share (W6.1, W6.2).
import { Link } from '@inertiajs/react';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import type { ReactNode } from 'react';
import { Button } from '@/components/ui/button';
import { formatCount } from '@/lib/format';

/** Nothing recorded, said once and quietly. */
export function Blank() {
    return <span className="text-muted-foreground"><span aria-hidden>–</span><span className="sr-only">Not recorded</span></span>;
}

/**
 * Previous and Next, for a list longer than a page. `shown` are on this one.
 * Another page has an address, or is asked for with `onPage` where the list
 * has none, as Search.
 */
export function ListPages({ page, perPage, shown, total, url, onPage }: { page: number; perPage: number; shown: number; total: number } & (
    { url: (page: number) => string; onPage?: undefined } | { url?: undefined; onPage: (page: number) => void }
)) {
    const pages = Math.ceil(total / perPage);
    if (pages <= 1) return null;
    const first = (page - 1) * perPage + 1;
    const step = (label: string, to: number, content: ReactNode) => (to < 1 || to > pages
        ? <Button variant="outline" size="sm" disabled key={label}>{content}</Button>
        : onPage ? <Button type="button" variant="outline" size="sm" key={label} onClick={() => onPage(to)}>{content}</Button>
        : <Button variant="outline" size="sm" asChild key={label}><Link href={url(to)} preserveState>{content}</Link></Button>);
    return (
        <nav aria-label="Pages of the list" className="flex flex-wrap items-center justify-between gap-3 border-t px-5 py-3 sm:px-6">
            <p className="text-sm text-muted-foreground tabular-nums">{first} to {first + shown - 1} of {formatCount(total)}<span className="sr-only">, page {page} of {pages}</span></p>
            <div className="flex gap-2">
                {step('Previous', page - 1, <><ChevronLeft aria-hidden />Previous</>)}
                {step('Next', page + 1, <>Next<ChevronRight aria-hidden /></>)}
            </div>
        </nav>
    );
}
