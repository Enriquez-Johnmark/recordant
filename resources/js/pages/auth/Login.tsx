import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { FieldError } from '@/components/field-error';
import { SignInWith } from '@/components/sign-in-accounts';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout from '@/layouts/AuthLayout';
import type { Provider } from '@/lib/sign-in-accounts';

export default function Login({ providers }: { providers: Provider[] }) {
    const form = useForm({ email: '', password: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/login', { onFinish: () => form.reset('password') });
    }

    return (
        <AuthLayout title="Sign in" description="Use the email address your company invited.">
            <Head title="Sign in" />
            <form onSubmit={submit} className="space-y-4">
                <div className="space-y-2">
                    <Label htmlFor="email">Email</Label>
                    <Input id="email" type="email" autoComplete="username" required
                        value={form.data.email} onChange={(e) => form.setData('email', e.target.value)} />
                    <FieldError message={form.errors.email} />
                </div>
                <div className="space-y-2">
                    <Label htmlFor="password">Password</Label>
                    <Input id="password" type="password" autoComplete="current-password" required
                        value={form.data.password} onChange={(e) => form.setData('password', e.target.value)} />
                    <FieldError message={form.errors.password} />
                </div>
                <Button type="submit" className="w-full" disabled={form.processing}>
                    Continue
                </Button>
                <p className="text-center text-sm">
                    <Link href="/forgot-password" className="underline underline-offset-4">Forgot your password?</Link>
                </p>
            </form>
            <SignInWith providers={providers} />
        </AuthLayout>
    );
}
