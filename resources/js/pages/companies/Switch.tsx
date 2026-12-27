import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';
import { CodeForm } from '@/components/code-form';
import { PasskeySignIn } from '@/components/passkey-sign-in';
import { Button } from '@/components/ui/button';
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
    /** Why only signing in another way leads there (W15.8). */
    asks: string | null;
};

// Switching company (W1.5, D-146): a fresh second step every time, the
// passkey first. Recovery codes are not taken here; someone who has lost both
// signs out and signs in with one.
export default function Switch({ company, current, passkey, app, asks }: Props) {
    const [way, setWay] = useState<Way>(passkey ? 'passkey' : 'app');
    const base = `/companies/${company.id}/switch`;
    if (asks) return <SignInAnotherWay company={company.name} current={current} asks={asks} />;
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

function SignInAnotherWay({ company, current, asks }: { company: string; current: string; asks: string }) {
    const title = `Switch to ${company}`;
    return (
        <AuthLayout title={title} description={asks}>
            <Head title={title} />
            <p className="text-sm">Sign out, then sign in that way to work there.</p>
            <Button asChild className="mt-4 w-full"><Link href="/logout" method="post" as="button">Sign out</Link></Button>
            <p className="mt-4 text-center text-sm text-muted-foreground">
                <Link href="/inbox" className="underline underline-offset-4 hover:text-foreground">Stay in {current}</Link>
            </p>
        </AuthLayout>
    );
}
