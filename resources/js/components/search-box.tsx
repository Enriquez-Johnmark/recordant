// The box of the Search page, which suggests Documents while someone types
// (W14.8, D-216): the titles that have the words so far, only of what they
// can open. They are links, which open the Document; Enter in the box
// searches as it always did.
// What is typed goes in the body of the request, like the search itself, so
// it is in no address (D-067). A box that cannot ask suggests nothing: the
// search still works.
import { Link, usePage } from '@inertiajs/react';
import { SearchIcon } from 'lucide-react';
import { type KeyboardEvent, useEffect, useRef, useState } from 'react';
import { Input } from '@/components/ui/input';
import { companyHeaders } from '@/lib/company';
import { stepped, suggestedLine, type Suggestion } from '@/lib/search';
import { xsrfToken } from '@/lib/webauthn';
import type { SharedProps } from '@/types';

/** How long typing pauses before the server is asked. */
const PAUSE = 200;

export function SearchBox({ id, describedBy, value, onChange }: { id: string; describedBy: string; value: string; onChange: (value: string) => void }) {
    /** What was typed since the last search or choice; none when nothing is to be suggested. */
    const [typed, setTyped] = useState<string | null>(null);
    const [found, setFound] = useState<Suggestion[]>([]);
    const box = useRef<HTMLInputElement>(null);
    const list = useRef<HTMLUListElement>(null);
    // Our staff get none (W9.1): each would be a page in the company's log.
    const visiting = usePage<SharedProps>().props.auth.company?.support_until;
    const asked = visiting ? '' : typed?.trim() ?? '';

    useEffect(() => {
        if (asked === '') return undefined;
        const left = new AbortController();
        const timer = setTimeout(async () => {
            let now: Suggestion[] = [];
            try {
                const answer = await fetch('/search/suggestions', {
                    method: 'POST',
                    credentials: 'same-origin',
                    headers: { Accept: 'application/json', 'Content-Type': 'application/json', 'X-XSRF-TOKEN': xsrfToken(), ...companyHeaders() },
                    body: JSON.stringify({ text: asked }),
                    signal: left.signal,
                });
                if (answer.ok) now = await answer.json() as Suggestion[];
            } catch {
                // Nothing to suggest, then.
            }
            if (!left.signal.aborted) setFound(now);
        }, PAUSE);
        return () => {
            clearTimeout(timer);
            left.abort();
        };
    }, [asked]);

    const shown = asked === '' ? [] : found;

    function close() {
        setTyped(null);
        setFound([]);
    }

    /** The arrow keys go from the box through the list and back; Escape closes it. */
    function press(event: KeyboardEvent<HTMLElement>) {
        if (shown.length === 0) return;
        if (event.key === 'Escape') {
            // In the box the browser would also empty it.
            event.preventDefault();
            box.current?.focus();
            close();
        } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
            event.preventDefault();
            const links = [...list.current?.querySelectorAll('a') ?? []];
            const to = stepped(links.findIndex((link) => link === document.activeElement), links.length, event.key);
            (links[to] ?? box.current)?.focus();
        }
    }

    return (
        <div className="relative min-w-0 grow" onBlur={(event) => !event.currentTarget.contains(event.relatedTarget) && close()}>
            <SearchIcon className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden />
            <Input id={id} ref={box} type="search" autoComplete="off" maxLength={200} aria-describedby={describedBy} className="h-11 bg-card pl-9 text-base md:text-base"
                value={value}
                onKeyDown={(event) => {
                    // The form searches.
                    if (event.key === 'Enter') close();
                    else press(event);
                }}
                onChange={(event) => {
                    setTyped(event.target.value);
                    onChange(event.target.value);
                }} />
            {shown.length > 0 && (
                <ul ref={list} aria-label="Documents with this in the title" className="absolute top-full right-0 left-0 z-20 mt-1 overflow-hidden rounded-md border bg-popover py-1 text-popover-foreground shadow-md">
                    {shown.map((one) => (
                        <li key={one.id}>
                            <Link href={`/documents/${one.id}`} onKeyDown={press} className="block px-3 py-2 text-sm outline-none hover:bg-accent focus-visible:bg-accent focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:ring-inset">
                                <span className="block font-medium break-words">{one.title}</span>
                                <span className="block text-xs break-words text-muted-foreground">{one.type_name} · {one.folder}</span>
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
            <output aria-live="polite" className="sr-only">{suggestedLine(shown.length)}</output>
        </div>
    );
}
