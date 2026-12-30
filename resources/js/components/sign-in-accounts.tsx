// Signing in with a Google or Microsoft account (W15.8, D-221): the buttons
// on the sign-in page, the accounts on the Account page, and what a company
// requires on its settings page.
import { router, useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';
import { FieldError } from '@/components/field-error';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { formatDate } from '@/lib/format';
import { accountsOf, type Provider, providerName, type With } from '@/lib/sign-in-accounts';

/** Each provider's own mark, in its own colours, as they ask of us. */
function Mark({ provider }: { provider: Provider }) {
    if (provider === 'microsoft') {
        return (
            <svg viewBox="0 0 21 21" className="size-4 shrink-0" aria-hidden>
                <path fill="#f25022" d="M1 1h9v9H1z" /><path fill="#7fba00" d="M11 1h9v9h-9z" />
                <path fill="#00a4ef" d="M1 11h9v9H1z" /><path fill="#ffb900" d="M11 11h9v9h-9z" />
            </svg>
        );
    }
    return (
        <svg viewBox="0 0 48 48" className="size-4 shrink-0" aria-hidden>
            <path fill="#ea4335" d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z" />
            <path fill="#4285f4" d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z" />
            <path fill="#fbbc05" d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z" />
            <path fill="#34a853" d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z" />
        </svg>
    );
}

/** In place of the password, for the providers we have a client of. */
export function SignInWith({ providers }: { providers: Provider[] }) {
    if (providers.length === 0) return null;
    return (
        <>
            <p className="my-5 flex items-center gap-3 text-xs text-muted-foreground before:h-px before:flex-1 before:bg-border after:h-px after:flex-1 after:bg-border">or</p>
            <div className="grid gap-2">
                {providers.map((provider) => (
                    <Button key={provider} asChild variant="outline" className="w-full">
                        <a href={`/auth/${provider}/redirect`}><Mark provider={provider} /> Continue with {providerName[provider]}</a>
                    </Button>
                ))}
            </div>
        </>
    );
}

export type Account = { provider: Provider; since: string; last_used: string };

/** On the Account page: which accounts sign the person in. Nothing for
 * someone who has none: one is added by signing in with it. */
export function SignInAccounts({ accounts }: { accounts: Account[] }) {
    const reentry = useReentry();
    const [busy, setBusy] = useState(false);
    if (accounts.length === 0) return null;

    function remove(provider: Provider) {
        const send = () => router.delete(`/account/sign-in/${provider}`, {
            preserveScroll: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onError: (errors) => reentry.askIfNeeded(errors, send),
        });
        send();
    }

    return (
        <section aria-labelledby="accounts-title" className="mt-10">
            <h2 id="accounts-title" className="text-base font-semibold">Google and Microsoft</h2>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                These accounts sign you in in place of your password. Your second step stays the same.
            </p>
            <ul className="mt-4 divide-y rounded-lg border bg-card">
                {accounts.map((account) => (
                    <li key={account.provider} className="flex flex-wrap items-center gap-x-3 gap-y-2 px-4 py-3 sm:px-5">
                        <Mark provider={account.provider} />
                        <div className="min-w-0 flex-1">
                            <span className="font-medium">{providerName[account.provider]}</span>
                            <p className="mt-0.5 text-sm text-muted-foreground">Since {formatDate(account.since)} · Last used {formatDate(account.last_used)}</p>
                        </div>
                        <Button variant="outline" size="sm" disabled={busy} onClick={() => remove(account.provider)} aria-label={`Remove ${providerName[account.provider]}`}>Remove</Button>
                    </li>
                ))}
            </ul>
            {reentry.dialog}
        </section>
    );
}

/** On the Company settings page: what everyone must sign in with. */
export function RequiredSignIn({ provider, organisation, signedInWith, offered }: { provider: Provider | null; organisation: string | null; signedInWith: With | null; offered: boolean }) {
    const { errors } = usePage().props as { errors?: Record<string, string> };
    const form = useForm({});
    const reentry = useReentry();
    const required = provider && organisation;

    function send(ask: boolean) {
        form.transform(() => ({ required: ask }));
        form.post('/company-settings/sign-in', {
            preserveScroll: true,
            onError: (problems) => reentry.askIfNeeded(problems, () => send(ask)),
        });
    }

    return (
        <section aria-labelledby="sign-in-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
            <h2 id="sign-in-title" className="text-base font-semibold">How everyone signs in</h2>
            {required ? (
                <>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        Everyone who works here signs in with {accountsOf(provider, organisation)}. A password alone does not open this company, and someone whose account you close there can no longer get in.
                    </p>
                    {/* Keys, or one button fades into the other. */}
                    <Button key="allow" variant="outline" className="mt-5" disabled={form.processing} onClick={() => send(false)}>Allow passwords again</Button>
                </>
            ) : signedInWith?.organisation ? (
                <>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        People sign in with their password, or with Google or Microsoft if they like. You can require {accountsOf(signedInWith.provider, signedInWith.organisation)}, as you signed in with yourself. Anyone signed in another way is signed out at their next click.
                    </p>
                    <Button key="require" className="mt-5" disabled={form.processing} onClick={() => send(true)}>Require {providerName[signedInWith.provider]} of everyone</Button>
                </>
            ) : !offered ? (
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">People sign in with their email address and password.</p>
            ) : (
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                    People sign in with their password, or with Google or Microsoft if they like. To require your company’s Google Workspace or Microsoft accounts, first sign in with yours, and then come back here.
                </p>
            )}
            {errors?.required && <div className="mt-2"><FieldError message={errors.required} /></div>}
            {reentry.dialog}
        </section>
    );
}
