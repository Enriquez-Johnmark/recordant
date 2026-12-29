import { type ReactNode, useCallback, useEffect, useRef, useState } from 'react';

/** A form that opens in place, by what it changes. Escape closes it when `onClose` is given. */
export function InPlace({ id, title, hint, as: Heading = 'h3', onClose, children }: {
    id?: string;
    title: string;
    hint?: string;
    as?: 'h2' | 'h3' | 'h4';
    onClose?: () => void;
    children: ReactNode;
}) {
    const section = useRef<HTMLElement>(null);

    // A menu opened from the form sits outside it in the page, so its own
    // Escape does not come here.
    useEffect(() => {
        const element = section.current;
        if (!element || !onClose) return undefined;
        const onKeyDown = (event: KeyboardEvent) => {
            if (event.key === 'Escape' && !event.defaultPrevented) onClose();
        };
        element.addEventListener('keydown', onKeyDown);
        return () => element.removeEventListener('keydown', onKeyDown);
    }, [onClose]);

    return (
        <section ref={section} id={id} aria-label={title} className="mt-5 rounded-lg border bg-card p-5">
            <Heading className="text-base font-semibold">{title}</Heading>
            {hint && <p className="mt-1 max-w-prose text-sm text-muted-foreground">{hint}</p>}
            <div className="mt-4">{children}</div>
        </section>
    );
}

/**
 * Which form is open, one at a time. Closing it gives focus back to the
 * button that opened it, or to `fallback` when the change took that away.
 */
export function useOneOpen<Name extends string>(fallback: (name: Name | null) => HTMLElement | null) {
    const [open, setOpen] = useState<Name | null>(null);
    const opener = useRef<HTMLElement | null>(null);
    const last = useRef<Name | null>(null);

    const toggle = useCallback((name: Name) => {
        opener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
        last.current = name;
        setOpen((now) => (now === name ? null : name));
    }, []);

    const close = useCallback(() => {
        setOpen(null);
        requestAnimationFrame(() => {
            // What was made is there to be copied, and has the focus (CopyNow).
            if (document.activeElement?.hasAttribute('data-copy-now')) return;
            (opener.current?.isConnected ? opener.current : fallback(last.current))?.focus();
        });
    }, [fallback]);

    return { open, toggle, close };
}
