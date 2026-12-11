import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';

/** The code step's form: a 6-digit app code, or a recovery code (W1.6). */
export function CodeForm({ action, submitLabel, kind = 'app' }: {
    action: string;
    submitLabel: string;
    kind?: 'app' | 'recovery';
}) {
    const form = useForm({ code: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(action, { onError: () => form.reset('code') });
    }

    const field = kind === 'app'
        ? { label: '6-digit code', inputMode: 'numeric' as const, autoComplete: 'one-time-code', pattern: '[0-9 ]*', maxLength: 7 }
        : { label: 'Recovery code', inputMode: 'text' as const, autoComplete: 'off', pattern: undefined, maxLength: 32 };

    return (
        <form onSubmit={submit} className="space-y-4">
            <div className="space-y-2">
                <Label htmlFor="code">{field.label}</Label>
                <Input id="code" inputMode={field.inputMode} autoComplete={field.autoComplete} pattern={field.pattern}
                    maxLength={field.maxLength} required autoCapitalize="none" spellCheck={false}
                    placeholder={kind === 'recovery' ? 'xxxxx-xxxxx' : undefined}
                    className="text-center font-mono text-lg tracking-[0.4em] placeholder:tracking-[0.2em]"
                    value={form.data.code} onChange={(e) => form.setData('code', e.target.value)} />
                <FieldError message={form.errors.code} />
            </div>
            <Button type="submit" className="w-full" disabled={form.processing}>
                {form.processing ? 'Checking…' : submitLabel}
            </Button>
        </form>
    );
}
