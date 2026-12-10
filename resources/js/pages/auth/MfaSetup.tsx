import { Head } from '@inertiajs/react';
import { CodeForm } from '@/components/code-form';
import AuthLayout from '@/layouts/AuthLayout';

export default function MfaSetup({ qr, secret }: { qr: string; secret: string }) {
    return (
        <AuthLayout title="Set up your authenticator app" description="Recordant asks for a code from your phone each time you sign in.">
            <Head title="Set up your authenticator app" />
            <ol className="mb-6 list-decimal space-y-3 pl-5 text-sm">
                <li>Open an authenticator app, such as Google Authenticator or Microsoft Authenticator.</li>
                <li>
                    Scan this code.
                    <img src={qr} alt="QR code for your authenticator app" className="mt-2 size-44 rounded-md border bg-white p-1" />
                    <span className="mt-2 block text-muted-foreground">
                        Can't scan it? Enter this key: <code className="font-mono text-foreground break-all">{secret}</code>
                    </span>
                </li>
                <li>Enter the 6-digit code the app shows.</li>
            </ol>
            <CodeForm action="/mfa/setup" submitLabel="Turn on and sign in" />
        </AuthLayout>
    );
}
