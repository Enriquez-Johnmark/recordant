import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';
import { CodeForm } from '@/components/code-form';
import { PasskeySignIn } from '@/components/passkey-sign-in';
import AuthLayout from '@/layouts/AuthLayout';

type Way = 'passkey' | 'app';

const copy: Record<Way, { description: string; switchLabel: string }> = {
    passkey: {
        description: 'Use the fingerprint, face or PIN on your phone or computer.',
        switchLabel: 'Use your passkey instead',
    },
    app: {
        description: 'Open your authenticator app and enter the 6-digit code for Recordant.',
        switchLabel: 'Use your authenticator app instead',
    },
};

type Props = {
    company: { id: string; name: string };
    current: string;
    passkey: boolean;
    app: boolean;
};

// Switching company (W1.5, D-146): a fresh second step every time, the
// passkey first. Recovery codes are not taken here; someone who has lost both
// signs out and signs in with one.
export default function Switch({ company, current, passkey, app }: Props) {
    const [way, setWay] = useState<Way>(passkey ? 'passkey' : 'app');
    const base = `/companies/${company.id}/switch`;
    const other: Way | null = way === 'passkey' ? (app ? 'app' : null) : (passkey ? 'passkey' : null);
    const title = `Switch to ${company.name}`;
    const description = passkey || app
        ? `Confirm it's you to start working there. ${copy[way].description}`
        : "Confirm it's you to start working there.";

    return (
        <AuthLayout title={title} description={description}>
            <Head title={title} />
            {!passkey && !app && (
                <p className="text-sm">
                    Your account has no passkey or authenticator app to confirm with. Sign out, then sign in again to set one up.
                </p>
            )}
            {(passkey || app) && way === 'passkey' && (
                <PasskeySignIn optionsUrl={`${base}/passkey/options`} answerUrl={`${base}/passkey`} restartUrl="/inbox" />
            )}
            {(passkey || app) && way === 'app' && <CodeForm key="app" action={base} submitLabel={`Switch to ${company.name}`} />}
            <div className="mt-4 flex flex-col items-center gap-2 text-sm text-muted-foreground">
                {other && (
                    <button type="button" className="underline underline-offset-4 hover:text-foreground" onClick={() => setWay(other)}>
                        {copy[other].switchLabel}
                    </button>
                )}
                <Link href="/inbox" className="underline underline-offset-4 hover:text-foreground">Stay in {current}</Link>
            </div>
        </AuthLayout>
    );
}
