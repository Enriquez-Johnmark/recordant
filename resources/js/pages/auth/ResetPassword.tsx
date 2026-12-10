import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout from '@/layouts/AuthLayout';

type Props = { token: string; email: string; usable: boolean };

export default function ResetPassword({ token, email, usable }: Props) {
    const form = useForm({ token, email, password: '', password_confirmation: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/reset-password', { onFinish: () => form.reset('password', 'password_confirmation') });
    }

    if (!usable) {
        return (
            <AuthLayout title="This link no longer works" description="Reset links work once, for 60 minutes.">
                <Head title="Reset your password" />
                <p className="text-center text-sm">
                    <Link href="/forgot-password" className="underline underline-offset-4">Ask for a new link</Link>
                </p>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout title="Choose a new password" description="At least 12 characters. A few unrelated words make a good one.">
            <Head title="Reset your password" />
            <form onSubmit={submit} className="space-y-4">
                <div className="space-y-2">
                    <Label htmlFor="email">Email</Label>
                    <Input id="email" type="email" autoComplete="username" readOnly value={form.data.email} />
                    <FieldError message={form.errors.email} />
                </div>
                <div className="space-y-2">
                    <Label htmlFor="password">New password</Label>
                    <Input id="password" type="password" autoComplete="new-password" required minLength={12} maxLength={64}
                        value={form.data.password} onChange={(e) => form.setData('password', e.target.value)} />
                    <FieldError message={form.errors.password} />
                </div>
                <div className="space-y-2">
                    <Label htmlFor="password_confirmation">New password again</Label>
                    <Input id="password_confirmation" type="password" autoComplete="new-password" required
                        value={form.data.password_confirmation}
                        onChange={(e) => form.setData('password_confirmation', e.target.value)} />
                </div>
                <Button type="submit" className="w-full" disabled={form.processing}>
                    Change password
                </Button>
            </form>
        </AuthLayout>
    );
}
