import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';
import { CodeForm } from '@/components/code-form';
import { PasskeySignIn } from '@/components/passkey-sign-in';
import AuthLayout from '@/layouts/AuthLayout';

type Way = 'passkey' | 'app' | 'recovery';

const copy: Record<Way, { title: string; description: string; switchLabel: string }> = {
    passkey: {
        title: 'Use your passkey',
        description: 'Use the fingerprint, face or PIN on your phone or computer to finish signing in.',
        switchLabel: 'Use your passkey instead',
    },
    app: {
        title: 'Enter your code',
        description: 'Open your authenticator app and enter the 6-digit code for Recordant.',
        switchLabel: 'Use your authenticator app instead',
    },
    recovery: {
        title: 'Enter a recovery code',
        description: 'Enter one of the recovery codes you saved when you set up two-step sign-in. Each code works once.',
        switchLabel: 'Use a recovery code',
    },
};

// The second step (W1.6, D-144): a passkey first when the person has one,
// the authenticator app when they have that, and a recovery code if both
// are lost.
export default function MfaChallenge({ passkey, app }: { passkey: boolean; app: boolean }) {
    const [way, setWay] = useState<Way>(passkey ? 'passkey' : 'app');
    const others = (['passkey', 'app', 'recovery'] as Way[]).filter((other) =>
        other !== way && (other === 'recovery' || (other === 'passkey' ? passkey : app)));

    return (
        <AuthLayout title={copy[way].title} description={copy[way].description}>
            <Head title={copy[way].title} />
            {way === 'passkey' && <PasskeySignIn />}
            {way === 'app' && <CodeForm key="app" action="/login/mfa" submitLabel="Sign in" />}
            {way === 'recovery' && <CodeForm key="recovery" kind="recovery" action="/login/recovery" submitLabel="Sign in" />}
            <div className="mt-4 flex flex-col items-center gap-2 text-sm text-muted-foreground">
                {others.map((other) => (
                    <button key={other} type="button" className="underline underline-offset-4 hover:text-foreground"
                        onClick={() => setWay(other)}>
                        {copy[other].switchLabel}
                    </button>
                ))}
                <Link href="/login" className="underline underline-offset-4 hover:text-foreground">Use a different account</Link>
            </div>
        </AuthLayout>
    );
}
