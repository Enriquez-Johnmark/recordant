import type { InputHTMLAttributes, ReactNode } from 'react';
import { FieldError } from '@/components/field-error';
import { Label } from '@/components/ui/label';

/** What an input says of its error or hint, which `Field` shows under it. */
export function wrong(id: string, error: string | undefined, hinted = false): Pick<InputHTMLAttributes<HTMLElement>, 'aria-invalid' | 'aria-describedby'> {
    return { 'aria-invalid': error ? true : undefined, 'aria-describedby': error || hinted ? `${id}-note` : undefined };
}

export function Field({ id, label, hint, error, children }: { id: string; label: string; hint?: string; error: string | undefined; children: ReactNode }) {
    return (
        <div className="grid min-w-0 content-start gap-1.5">
            <Label htmlFor={id}>{label}</Label>
            {children}
            {(error ?? hint) && <div id={`${id}-note`}>{error ? <FieldError message={error} /> : <p className="text-xs text-muted-foreground">{hint}</p>}</div>}
        </div>
    );
}
