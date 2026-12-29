// A file that opens only with a password, on the Document page (W14.7, D-219).
// Someone who changes the Document gives the password once, after reading what
// that means; from then on whoever downloads can have a copy without it.
import { router, useForm } from '@inertiajs/react';
import { Download, LockKeyhole, LockKeyholeOpen } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useAsking } from '@/lib/asking';
import { NO_UNLOCKED_COPY, type Unlock, whyNotUnlocked } from '@/lib/unlocking';

export function UnlockedCopy({ document, number, unlock, changes }: { document: string; number: number; unlock: Unlock; changes: boolean }) {
    const address = `/documents/${document}/versions/${number}/unlocked-copy`;
    const [asked, setAsked] = useState<'password' | 'removal' | null>(null);
    const { start, stop } = useAsking(3000, ['versions']);
    const waits = unlock.state === 'waiting' || unlock.state === 'removing';
    useEffect(() => {
        if (waits) start();
        return stop;
    }, [waits, start, stop]);
    const failed = unlock.state === 'failed';
    const why = changes && failed ? whyNotUnlocked(unlock.reason) : null;

    return (
        <>
            {unlock.state === 'ready' && (
                <Button asChild variant="outline" size="sm">
                    <a href={`${address}/download`} aria-label={`Download unlocked copy, v${number}`}><Download aria-hidden /> Download unlocked copy</a>
                </Button>
            )}
            {unlock.state === 'ready' && changes && (
                <Button variant="ghost" size="sm" onClick={() => setAsked('removal')} aria-label={`Remove unlocked copy, v${number}`}><LockKeyhole aria-hidden /> Remove unlocked copy</Button>
            )}
            {changes && !unlock.signed && (failed || unlock.state === 'none') && (
                <Button variant="outline" size="sm" onClick={() => setAsked('password')} aria-label={`${failed ? 'Try again to unlock' : 'Unlock with password'}, v${number}`}>
                    <LockKeyholeOpen aria-hidden /> {failed ? 'Try again' : 'Unlock with password'}
                </Button>
            )}
            <output className="block w-full max-w-prose text-xs text-muted-foreground empty:hidden">
                {unlock.state === 'waiting' && <span>Unlocking and checking for viruses. You can leave this page.</span>}
                {unlock.state === 'removing' && <span>Removing the unlocked copy and its text.</span>}
                {unlock.state === 'ready' && <span>The unlocked copy opens without the password and was checked for viruses. The original stays the record.</span>}
                {why && <span className="text-destructive">{why}</span>}
                {changes && unlock.signed && <span>{NO_UNLOCKED_COPY}</span>}
            </output>
            {asked === 'password' && <PasswordDialog address={address} onDone={() => setAsked(null)} />}
            {asked === 'removal' && <RemovalDialog address={address} onDone={() => setAsked(null)} />}
        </>
    );
}

function PasswordDialog({ address, onDone }: { address: string; onDone: () => void }) {
    const form = useForm({ password: '' });
    const input = useRef<HTMLInputElement>(null);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(address, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onDone,
            onError: () => {
                form.reset('password');
                input.current?.focus();
            },
        });
    }

    return (
        <Dialog open onOpenChange={(next) => !next && !form.processing && onDone()}>
            <DialogContent showCloseButton={false}>
                <form onSubmit={submit} noValidate className="grid gap-4">
                    <DialogHeader>
                        <DialogTitle>Unlock this file</DialogTitle>
                        <DialogDescription>
                            We make a copy that opens without the password, check it for viruses and make its text searchable. Everyone who can download this Document can then download that copy.
                        </DialogDescription>
                    </DialogHeader>
                    <div className="grid gap-1.5">
                        <Label htmlFor="file-password">Password of the file</Label>
                        <Input id="file-password" ref={input} type="password" autoComplete="off" maxLength={72} value={form.data.password}
                            aria-invalid={form.errors.password ? true : undefined}
                            aria-describedby={form.errors.password ? undefined : 'file-password-hint'}
                            onChange={(e) => form.setData('password', e.target.value)} />
                        {form.errors.password ? (
                            <FieldError message={form.errors.password} />
                        ) : (
                            <p id="file-password-hint" className="text-xs text-muted-foreground">Not your own password. We use it once and don’t keep it.</p>
                        )}
                    </div>
                    <DialogFooter>
                        <Button type="button" variant="ghost" onClick={onDone} disabled={form.processing}>Cancel</Button>
                        <Button type="submit" disabled={form.processing || form.data.password === ''}>{form.processing ? 'Sending…' : 'Unlock file'}</Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}

function RemovalDialog({ address, onDone }: { address: string; onDone: () => void }) {
    const [busy, setBusy] = useState(false);

    function remove() {
        router.delete(address, {
            preserveScroll: true,
            preserveState: true,
            onStart: () => setBusy(true),
            onSuccess: onDone,
            onFinish: () => setBusy(false),
        });
    }

    return (
        <Dialog open onOpenChange={(next) => !next && !busy && onDone()}>
            <DialogContent showCloseButton={false}>
                <DialogHeader>
                    <DialogTitle>Remove the unlocked copy?</DialogTitle>
                    <DialogDescription>
                        The file then opens only with its password, and search no longer finds its words. Copies people downloaded stay with them.
                    </DialogDescription>
                </DialogHeader>
                <DialogFooter>
                    <Button type="button" variant="ghost" onClick={onDone} disabled={busy}>Cancel</Button>
                    <Button type="button" variant="destructive" onClick={remove} disabled={busy}>{busy ? 'Removing…' : 'Remove unlocked copy'}</Button>
                </DialogFooter>
            </DialogContent>
        </Dialog>
    );
}
