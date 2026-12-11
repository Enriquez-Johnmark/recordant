import { Head, router, usePage } from '@inertiajs/react';
import { KeyRound } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import { CodeForm } from '@/components/code-form';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout from '@/layouts/AuthLayout';
import {
    type BrowserCredential,
    credentialJson,
    deviceName,
    fetchOptions,
    OptionsRefused,
    passkeysSupported,
    promptFailure,
    toCreationOptions,
} from '@/lib/webauthn';

// The first sign-in (W1.6, D-144): a passkey is recommended; an
// authenticator app is the other way.
export default function MfaSetup({ qr, secret }: { qr: string; secret: string }) {
    const [way, setWay] = useState<'passkey' | 'app'>(passkeysSupported() ? 'passkey' : 'app');

    return (
        <AuthLayout title="Set up two-step sign-in"
            description="After your password, Recordant asks for a second step each time you sign in.">
            <Head title="Set up two-step sign-in" />
            {way === 'passkey' ? <AddPasskey /> : <AddApp qr={qr} secret={secret} />}
            <div className="mt-4 flex flex-col items-center text-sm text-muted-foreground">
                {way === 'passkey' ? (
                    <button type="button" className="underline underline-offset-4 hover:text-foreground" onClick={() => setWay('app')}>
                        Use an authenticator app instead
                    </button>
                ) : passkeysSupported() && (
                    <button type="button" className="underline underline-offset-4 hover:text-foreground" onClick={() => setWay('passkey')}>
                        Use a passkey instead (recommended)
                    </button>
                )}
            </div>
        </AuthLayout>
    );
}

function AddPasskey() {
    const errors = usePage().props.errors as Record<string, string> | undefined;
    const [name, setName] = useState(() => deviceName(navigator.userAgent));
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const message = problem ?? errors?.credential ?? errors?.code;

    async function add(event: FormEvent) {
        event.preventDefault();
        setBusy(true);
        setProblem(null);
        let options;
        try {
            options = await fetchOptions('/mfa/setup/passkey/options');
        } catch (error) {
            setBusy(false);
            if (error instanceof OptionsRefused && error.restart) {
                router.visit('/login');
                return;
            }
            setProblem(error instanceof Error ? error.message : promptFailure(error));
            return;
        }

        let credential;
        try {
            credential = await navigator.credentials.create({ publicKey: toCreationOptions(options) });
        } catch (error) {
            setBusy(false);
            setProblem(promptFailure(error));
            return;
        }
        if (!credential) {
            setBusy(false);
            setProblem(promptFailure(null));
            return;
        }

        router.post(
            '/mfa/setup/passkey',
            { name, credential: JSON.stringify(credentialJson(credential as unknown as BrowserCredential)) },
            { onFinish: () => setBusy(false) },
        );
    }

    return (
        <form onSubmit={add} className="space-y-4">
            <div className="flex items-start gap-3">
                <KeyRound className="mt-0.5 size-5 shrink-0 text-primary" aria-hidden />
                <div className="space-y-1 text-sm">
                    <p className="font-medium">Add a passkey <span className="font-normal text-muted-foreground">(recommended)</span></p>
                    <p className="text-muted-foreground">
                        A passkey uses the fingerprint, face or PIN on your phone or computer. There's no code to type.
                    </p>
                </div>
            </div>
            <div className="space-y-2">
                <Label htmlFor="passkey-name">Passkey name</Label>
                <Input id="passkey-name" required maxLength={60} value={name} onChange={(event) => setName(event.target.value)} />
                {errors?.name
                    ? <FieldError message={errors.name} />
                    : <p className="text-xs text-muted-foreground">So you can tell your passkeys apart later.</p>}
            </div>
            <Button type="submit" className="w-full" disabled={busy}>
                {busy ? 'Waiting for your device…' : 'Add passkey'}
            </Button>
            <FieldError message={message} />
        </form>
    );
}

function AddApp({ qr, secret }: { qr: string; secret: string }) {
    return (
        <>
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
        </>
    );
}
