import { cn } from 'cn';

const tones = {
    ok: 'bg-ok-soft text-ok',
    warn: 'bg-warn-soft text-warn',
    neutral: 'bg-muted text-foreground',
} as const;

/** A state in words, as a pill with a dot (DESIGN.md, Status labels). */
export function StatusLabel({ tone, children, className }: { tone: keyof typeof tones; children: string; className?: string }) {
    return (
        <span className={cn('inline-flex shrink-0 items-center gap-1.5 rounded-full px-2 py-0.5 text-xs font-medium whitespace-nowrap', tones[tone], className)}>
            <span className="size-1.5 rounded-full bg-current" aria-hidden />
            {children}
        </span>
    );
}
