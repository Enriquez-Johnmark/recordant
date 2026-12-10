import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';

export function CodeForm({ action, submitLabel }: { action: string; submitLabel: string }) {
    const form = useForm({ code: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(action, { onError: () => form.reset('code') });
    }

    return (
        <form onSubmit={submit} className="space-y-4">
            <div className="space-y-2">
                <Label htmlFor="code">6-digit code</Label>
                <Input id="code" inputMode="numeric" autoComplete="one-time-code" pattern="[0-9 ]*" maxLength={7} autoFocus required
                    className="text-center font-mono text-lg tracking-[0.4em]"
                    value={form.data.code} onChange={(e) => form.setData('code', e.target.value)} />
                <FieldError message={form.errors.code} />
            </div>
            <Button type="submit" className="w-full" disabled={form.processing}>
                {submitLabel}
            </Button>
        </form>
    );
}
