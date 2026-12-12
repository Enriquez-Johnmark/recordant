import { router, usePage } from '@inertiajs/react';
import { KeyRound } from 'lucide-react';
import { useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import {
    type BrowserCredential,
    credentialJson,
    fetchOptions,
    OptionsRefused,
    promptFailure,
    toRequestOptions,
} from '@/lib/webauthn';

/**
 * The second step with a passkey (W1.6): options, the device's prompt, then
 * the answer. Sign-in by default; switching company (W1.5) passes its own
 * addresses, and where to go when the step has ended.
 */
export function PasskeySignIn({
    optionsUrl = '/login/passkey/options',
    answerUrl = '/login/passkey',
    restartUrl = '/login',
}: { optionsUrl?: string; answerUrl?: string; restartUrl?: string } = {}) {
    const errors = usePage().props.errors as Record<string, string> | undefined;
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const message = problem ?? errors?.credential ?? errors?.code;

    async function signIn() {
        setBusy(true);
        setProblem(null);
        let options;
        try {
            options = await fetchOptions(optionsUrl);
        } catch (error) {
            setBusy(false);
            if (error instanceof OptionsRefused && error.restart) {
                router.visit(restartUrl);
                return;
            }
            setProblem(error instanceof Error ? error.message : promptFailure(error));
            return;
        }

        let credential;
        try {
            credential = await navigator.credentials.get({ publicKey: toRequestOptions(options) });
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
            answerUrl,
            { credential: JSON.stringify(credentialJson(credential as unknown as BrowserCredential)) },
            { onFinish: () => setBusy(false) },
        );
    }

    return (
        <div className="space-y-4">
            <Button type="button" className="w-full" disabled={busy} onClick={signIn}>
                <KeyRound aria-hidden />
                {busy ? 'Waiting for your passkey…' : 'Use passkey'}
            </Button>
            <FieldError message={message} />
        </div>
    );
}
