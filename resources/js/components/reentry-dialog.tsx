import { useForm } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useCallback, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';

/**
 * Password re-entry (W1.9, D-143). A dangerous action the server refuses
 * with an error on `reentry` asks for the password here, then runs again,
 * so nothing typed into the page is lost. One re-entry lasts 10 minutes.
 * The dialog puts focus in the password field when it opens.
 *
 *     const reentry = useReentry();
 *     router.post(url, data, { onError: (errors) => reentry.askIfNeeded(errors, () => send()) });
 *     return <>{page}{reentry.dialog}</>;
 */
export function useReentry(): { askIfNeeded: (errors: Record<string, string>, again: () => void) => boolean; dialog: ReactNode } {
    const [again, setAgain] = useState<(() => void) | null>(null);

    const askIfNeeded = useCallback((errors: Record<string, string>, retry: () => void) => {
        if (!errors.reentry) return false;
        setAgain(() => retry);
        return true;
    }, []);

    const dialog = (
        <ReentryDialog
            open={again !== null}
            onCancel={() => setAgain(null)}
            onConfirmed={() => {
                const retry = again;
                setAgain(null);
                retry?.();
            }}
        />
    );

    return { askIfNeeded, dialog };
}

function ReentryDialog({ open, onCancel, onConfirmed }: { open: boolean; onCancel: () => void; onConfirmed: () => void }) {
    const form = useForm({ current_password: '' });
    const passwordInput = useRef<HTMLInputElement>(null);

    function submit(event: FormEvent) {
        event.preventDefault();
        // React passes this on to a form the dialog is written in, which would
        // then send itself in place of the password (W11.2).
        event.stopPropagation();
        form.post('/confirm-password', {
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => {
                form.reset();
                onConfirmed();
            },
            // Back to the field, so the next try needs no reaching for it.
            onError: () => {
                form.reset('current_password');
                passwordInput.current?.focus();
            },
        });
    }

    function cancel() {
        form.reset();
        form.clearErrors();
        onCancel();
    }

    return (
        <Dialog open={open} onOpenChange={(next) => !next && !form.processing && cancel()}>
            <DialogContent showCloseButton={false}>
                <form onSubmit={submit} noValidate className="grid gap-4">
                    <DialogHeader>
                        <DialogTitle>Enter your password to continue</DialogTitle>
                        <DialogDescription>
                            We ask again before anything that can’t be undone, changes what people can see or do, or takes records out.
                        </DialogDescription>
                    </DialogHeader>
                    <div className="grid gap-1.5">
                        <Label htmlFor="reentry-password">Your password</Label>
                        <Input id="reentry-password" ref={passwordInput} type="password" autoComplete="current-password" value={form.data.current_password}
                            aria-invalid={form.errors.current_password ? true : undefined}
                            aria-describedby={form.errors.current_password ? undefined : 'reentry-password-hint'}
                            onChange={(e) => form.setData('current_password', e.target.value)} />
                        {form.errors.current_password ? (
                            <FieldError message={form.errors.current_password} />
                        ) : (
                            <p id="reentry-password-hint" className="text-xs text-muted-foreground">
                                You won’t be asked again for 10 minutes.
                            </p>
                        )}
                    </div>
                    <DialogFooter>
                        <Button type="button" variant="ghost" onClick={cancel} disabled={form.processing}>Cancel</Button>
                        <Button type="submit" disabled={form.processing || form.data.current_password === ''}>
                            {form.processing ? 'Checking…' : 'Continue'}
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
