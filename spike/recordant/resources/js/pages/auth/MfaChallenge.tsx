import { Head, Link } from '@inertiajs/react';
import { CodeForm } from '@/components/code-form';
import AuthLayout from '@/layouts/AuthLayout';

export default function MfaChallenge() {
    return (
        <AuthLayout title="Enter your code" description="Open your authenticator app and enter the 6-digit code for Recordant.">
            <Head title="Enter your code" />
            <CodeForm action="/login/mfa" submitLabel="Sign in" />
            <p className="mt-4 text-center text-sm text-muted-foreground">
                <Link href="/login" className="underline underline-offset-4">Use a different account</Link>
            </p>
        </AuthLayout>
    );
}
