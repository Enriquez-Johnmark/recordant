import { type InputHTMLAttributes, type ReactNode, type RefObject, useEffect, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Label } from '@/components/ui/label';

/** What an input says of its error or hint, which `Field` shows under it. */
export function wrong(id: string, error: string | undefined, hinted = false): Pick<InputHTMLAttributes<HTMLElement>, 'aria-invalid' | 'aria-describedby'> {
    return { 'aria-invalid': error ? true : undefined, 'aria-describedby': error || hinted ? `${id}-note` : undefined };
}

export function Field({ id, label, hint, error, children }: { id: string; label: string; hint?: string | undefined; error: string | undefined; children: ReactNode }) {
    return (
        <div className="grid min-w-0 grid-cols-1 content-start gap-1.5">
            <Label htmlFor={id}>{label}</Label>
            {children}
            {(error ?? hint) && <div id={`${id}-note`}>{error ? <FieldError message={error} /> : <p className="text-xs text-muted-foreground">{hint}</p>}</div>}
        </div>
    );
}

/**
 * For a long form: what to call when it is refused, to go to the first
 * thing to put right. It waits until the errors are drawn, which on a slow
 * computer is later than the next frame.
 */
export function useFirstWrong(form: RefObject<HTMLFormElement | null>) {
    const [refusals, setRefusals] = useState(0);
    useEffect(() => {
        if (refusals > 0) form.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
    }, [form, refusals]);
    return () => setRefusals((now) => now + 1);
}
