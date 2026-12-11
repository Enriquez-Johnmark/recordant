import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';
import { CodeForm } from '@/components/code-form';
import AuthLayout from '@/layouts/AuthLayout';

export default function MfaChallenge() {
    // Lost the phone? One of the saved recovery codes takes its place (W1.6).
    const [recovery, setRecovery] = useState(false);

    const copy = recovery
        ? {
            title: 'Enter a recovery code',
            description: 'Enter one of the recovery codes you saved when you set up two-step sign-in. Each code works once.',
            switchLabel: 'Use your authenticator app instead',
        }
        : {
            title: 'Enter your code',
            description: 'Open your authenticator app and enter the 6-digit code for Recordant.',
            switchLabel: 'Use a recovery code',
        };

    return (
        <AuthLayout title={copy.title} description={copy.description}>
            <Head title={copy.title} />
            {recovery
                ? <CodeForm key="recovery" kind="recovery" action="/login/recovery" submitLabel="Sign in" />
                : <CodeForm key="app" action="/login/mfa" submitLabel="Sign in" />}
            <div className="mt-4 flex flex-col items-center gap-2 text-sm text-muted-foreground">
                <button type="button" className="underline underline-offset-4 hover:text-foreground"
                    onClick={() => setRecovery(!recovery)}>
                    {copy.switchLabel}
                </button>
                <Link href="/login" className="underline underline-offset-4 hover:text-foreground">Use a different account</Link>
            </div>
        </AuthLayout>
    );
}
