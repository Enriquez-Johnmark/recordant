import { Head, router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { Button } from '@/components/ui/button';
import AuthLayout from '@/layouts/AuthLayout';

export default function VerifyEmail({ email }: { email: string }) {
    const form = useForm({});

    function resend(event: FormEvent) {
        event.preventDefault();
        form.post('/verify-email');
    }

    return (
        <AuthLayout title="Check your email" description={`We've sent a link to ${email}. Open it to start using Recordant.`}>
            <Head title="Verify your email" />
            <form onSubmit={resend} className="space-y-4">
                <p className="text-sm text-muted-foreground">The link works for 60 minutes. Check your spam folder if it hasn't arrived.</p>
                <Button type="submit" className="w-full" disabled={form.processing}>
                    Email me a new link
                </Button>
                <Button type="button" variant="ghost" className="w-full" onClick={() => router.post('/logout')}>
                    Sign out
                </Button>
            </form>
        </AuthLayout>
    );
}
