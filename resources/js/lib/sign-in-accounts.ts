// Google and Microsoft accounts that sign people in (W15.8, D-221).
export type Provider = 'google' | 'microsoft';

/** What a session signed in with, when it was not a password. */
export type With = { provider: Provider; organisation: string | null };

export const providerName: Record<Provider, string> = { google: 'Google', microsoft: 'Microsoft' };

/** Whose accounts a requirement is about, as the Company settings page says
 * it. A Microsoft tenant is a long id that means nothing to anyone. */
export function accountsOf(provider: Provider, organisation: string): string {
    return provider === 'google' ? `a Google account of ${organisation}` : 'a Microsoft account of your company';
}
