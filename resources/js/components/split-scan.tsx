// One scan that holds several papers (W14.4, D-249). What the worker found is
// only proposed: whoever sees the scan in the Inbox looks at where each
// Document begins and which pages go in none, changes it, and splits.
import { useForm } from '@inertiajs/react';
import { Scissors } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { formatCount } from '@/lib/format';
import { pagesSaid, partsOf, type ScanPage, startFrom, writePages } from '@/lib/splitting';
import { cn } from '@/lib/utils';
import type { InboxItem } from '@/types';

/** Above the filing form: what was found, or the way to split by hand. */
export function SplitNotice({ item, onOpen }: { item: InboxItem; onOpen: () => void }) {
    if (!item.can_split) return null;
    const many = item.found.papers.length;
    if (many === 0) {
        return (
            <div className="border-b px-5 py-3">
                <Button type="button" size="sm" variant="outline" id="split-scan" onClick={onOpen}><Scissors aria-hidden /> Split this scan</Button>
                {item.found.coming && <p className="mt-2 text-xs text-muted-foreground">Still looking at its pages. If it holds several papers, that is said here in a minute or two.</p>}
            </div>
        );
    }
    return (
        <section aria-labelledby="split-found" className="border-b bg-muted/60 p-5">
            <h3 id="split-found" className="flex items-center gap-2 text-sm font-semibold"><Scissors className="size-4 shrink-0 text-muted-foreground" aria-hidden /> This looks like {formatCount(many)} Documents in one scan</h3>
            <p className="mt-1 text-xs text-foreground/80">Check where each one begins and split it, or file it below as one.</p>
            <Button type="button" size="sm" className="mt-3" id="split-scan" onClick={onOpen}>Check the split</Button>
        </section>
    );
}

/** In place of the file and its form. */
export function SplitScan({ item, onClose }: { item: InboxItem; onClose: () => void }) {
    const count = item.preview?.pages ?? 0;
    const [pages, setPages] = useState(() => startFrom(item.found.papers, count));
    const parts = useMemo(() => partsOf(pages), [pages]);
    const made = parts.filter((part) => part.kept.length > 0);
    const form = useForm<{ parts: string[] }>({ parts: [] });
    const heading = useRef<HTMLHeadingElement>(null);
    useEffect(() => heading.current?.focus(), []);
    // The page goes to another Document, and the keyboard with it.
    const moved = useRef<number>(null);
    useEffect(() => {
        if (moved.current) document.getElementById(`starts-${moved.current}`)?.focus();
        moved.current = null;
    });

    function change(page: number, to: Partial<ScanPage>) {
        form.clearErrors();
        if (to.starts !== undefined) moved.current = page;
        setPages(pages.map((one) => (one.page === page ? { ...one, ...to } : one)));
    }

    function split() {
        form.transform(() => ({ parts: made.map((part) => writePages(part.kept)) }));
        form.post(`/inbox/${item.document_id}/split`);
    }

    // One of the pieces may be refused by its place in the list.
    const refused = Object.values(form.errors)[0];
    const numbers = new Map(made.map((part, n) => [part, n + 1]));

    return (
        <section aria-labelledby="split-title" className="flex min-h-0 flex-1 flex-col">
            <header className="space-y-1 border-b p-5">
                <h2 id="split-title" ref={heading} tabIndex={-1} className="font-semibold break-words outline-none">Split {item.filename}</h2>
                <p className="max-w-prose text-sm text-muted-foreground">Each Document becomes a file of its own in the Inbox. The scan is kept as it is.</p>
            </header>
            <div className="min-h-0 flex-1 space-y-8 overflow-y-auto bg-muted p-5">
                {parts.map((part) => {
                    const number = numbers.get(part);
                    const title = number ? `Document ${number}` : 'In no Document';
                    return (
                        <section key={part.pages[0]?.page} aria-label={title}>
                            <h3 className="text-sm font-semibold">
                                {title}
                                {number && <span className="font-normal text-muted-foreground">, {pagesSaid(part.kept)}</span>}
                            </h3>
                            <ul className="mt-3 grid grid-cols-2 gap-4 sm:grid-cols-[repeat(auto-fill,minmax(10rem,1fr))]">
                                {part.pages.map((page) => (
                                    <PageTile key={page.page} page={page} item={item} onChange={(to) => change(page.page, to)} />
                                ))}
                            </ul>
                        </section>
                    );
                })}
            </div>
            <footer className="space-y-3 border-t p-4">
                <FieldError message={refused} />
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <Button type="button" variant="outline" disabled={form.processing} onClick={onClose}>Cancel</Button>
                    <Button type="button" disabled={form.processing} onClick={split}>{made.length > 1 ? `Split into ${formatCount(made.length)} Documents` : 'Split'}</Button>
                </div>
            </footer>
        </section>
    );
}

function PageTile({ page: { page, starts, out }, item, onChange }: { page: ScanPage; item: InboxItem; onChange: (to: Partial<ScanPage>) => void }) {
    const drawn = page <= (item.preview?.ready ?? 0);
    const address = `/inbox/${item.document_id}/pages/${page}`;
    return (
        <li className="flex flex-col gap-2">
            <div className="flex aspect-[1/1.3] items-center justify-center overflow-hidden rounded-xs border bg-white">
                {drawn ? (
                    <a href={address} target="_blank" rel="noreferrer" aria-label={`Open page ${page} on its own, in a new tab`} className="flex size-full items-center justify-center focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring">
                        <img src={address} alt={`Page ${page}`} loading="lazy" className={cn('max-h-full max-w-full object-contain', out && 'opacity-40')} />
                    </a>
                ) : <span className="text-xs text-muted-foreground">No picture yet</span>}
            </div>
            <p className="text-xs font-medium tabular-nums">Page {page}{out && <span className="font-normal text-muted-foreground">, left out</span>}</p>
            <div className="flex flex-col items-stretch gap-1.5">
                {page > 1 && (starts || !out) && (
                    <Button type="button" size="sm" variant="outline" id={`starts-${page}`} aria-label={`${starts ? 'Join previous' : 'Start here'}: page ${page}`} onClick={() => onChange({ starts: !starts })}>
                        {starts ? 'Join previous' : 'Start here'}
                    </Button>
                )}
                <Button type="button" size="sm" variant="outline" aria-label={`${out ? 'Put back' : 'Leave out'}: page ${page}`} onClick={() => onChange({ out: !out })}>
                    {out ? 'Put back' : 'Leave out'}
                </Button>
            </div>
        </li>
    );
}
