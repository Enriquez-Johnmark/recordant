// Something that is shown this once, such as a connection's key (W15.1) or a
// share link (W12.1), with a button to copy it. It takes the focus.
import { Check, Copy, KeyRound, type LucideIcon } from 'lucide-react';
import { type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';

export function CopyNow({ secret, title, about, icon: Icon = KeyRound, children }: { secret: string; title: string; about: string; icon?: LucideIcon; children?: ReactNode }) {
    const [copied, setCopied] = useState(false);
    const heading = useRef<HTMLHeadingElement>(null);
    const id = useId();

    useEffect(() => heading.current?.focus(), []);
    useEffect(() => {
        if (!copied) return undefined;
        const timer = setTimeout(() => setCopied(false), 2000);
        return () => clearTimeout(timer);
    }, [copied]);

    async function copy() {
        await navigator.clipboard.writeText(secret);
        setCopied(true);
    }

    return (
        <section aria-labelledby={id} className="mt-6 rounded-lg border border-warn/25 bg-warn-soft p-5 sm:p-6">
            <h2 id={id} ref={heading} data-copy-now tabIndex={-1} className="flex items-center gap-2 text-base font-semibold text-warn outline-none">
                <Icon className="size-4 shrink-0" aria-hidden /> {title}
            </h2>
            <p className="mt-1 max-w-prose text-sm text-warn">{about}</p>
            <div className="mt-4 flex flex-wrap items-center gap-2">
                <code data-new-key className="min-w-0 rounded-md border bg-card px-3 py-2 font-mono text-sm break-all text-foreground">{secret}</code>
                <Button type="button" variant="outline" onClick={copy}>
                    {copied ? <Check aria-hidden /> : <Copy aria-hidden />}
                    {copied ? 'Copied' : 'Copy'}
                </Button>
            </div>
            {children && <p className="mt-3 text-sm text-warn">{children}</p>}
            <output aria-live="polite" className="sr-only">{copied ? 'Copied' : ''}</output>
        </section>
    );
}
