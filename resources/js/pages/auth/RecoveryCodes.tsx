import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { FieldError } from '@/components/field-error';
import { RecoveryCodeList } from '@/components/recovery-code-list';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';

// Shown once, after the first second step (W1.6, D-144). The person is
// signed in only once they say they have saved the codes.
export default function RecoveryCodes({ codes }: { codes: string[] }) {
    const form = useForm({ saved: false });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/mfa/recovery-codes');
    }

    return (
        <AuthLayout title="Save your recovery codes"
            description="If you lose your phone, each code signs you in once. Keep them somewhere safe, away from your phone. This is the only time they are shown.">
            <Head title="Save your recovery codes" />
            <RecoveryCodeList codes={codes} />
            <form onSubmit={submit} className="mt-6 space-y-4 border-t pt-5">
                <div className="space-y-2">
                    <label htmlFor="saved" className="flex items-start gap-3 text-sm font-medium">
                        <input id="saved" type="checkbox" checked={form.data.saved}
                            onChange={(e) => form.setData('saved', e.target.checked)}
                            className="mt-0.5 size-4 shrink-0 accent-primary" />
                        I've saved these codes somewhere safe
                    </label>
                    <FieldError message={form.errors.saved} />
                </div>
                <Button type="submit" className="w-full" disabled={!form.data.saved || form.processing}>
                    {form.processing ? 'Signing in…' : 'Continue'}
                </Button>
            </form>
        </AuthLayout>
    );
}
