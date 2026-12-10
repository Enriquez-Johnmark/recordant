import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout from '@/layouts/AuthLayout';

export default function ForgotPassword() {
    const form = useForm({ email: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/forgot-password');
    }

    return (
        <AuthLayout title="Reset your password" description="We'll email you a link to choose a new password.">
            <Head title="Reset your password" />
            <form onSubmit={submit} className="space-y-4">
                <div className="space-y-2">
                    <Label htmlFor="email">Email</Label>
                    <Input id="email" type="email" autoComplete="username" required
                        value={form.data.email} onChange={(e) => form.setData('email', e.target.value)} />
                    <FieldError message={form.errors.email} />
                </div>
                <Button type="submit" className="w-full" disabled={form.processing}>
                    Email me a link
                </Button>
                <p className="text-center text-sm">
                    <Link href="/login" className="underline underline-offset-4">Back to sign in</Link>
                </p>
            </form>
        </AuthLayout>
    );
}
