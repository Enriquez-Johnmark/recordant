import { usePage } from '@inertiajs/react';
import { CircleCheck, TriangleAlert } from 'lucide-react';
import type { ReactNode } from 'react';
import { LanguageChoice } from '@/components/language-choice';

// Sign-in, MFA, reset and verification pages (W1.3), in the design system of
// D-139: the shell bar with the product name, then one plain form panel.
export default function AuthLayout({ title, description, children }: { title: string; description: string; children: ReactNode }) {
    // A notice from the last step, such as "we've emailed a link" (W1.3).
    const flash = usePage().flash as { status?: unknown; refused?: unknown; left_alone?: unknown } | undefined;
    // Or that they were signed out while they were away (W1.7).
    const status = [flash?.status, flash?.left_alone].find((said) => typeof said === 'string') ?? null;
    // Why a Google or Microsoft account did not sign someone in (W15.8).
    const refused = typeof flash?.refused === 'string' ? flash.refused : null;

    return (
        <div className="flex min-h-screen flex-col bg-background">
            <header className="bg-shell">
                <div className="mx-auto flex max-w-6xl items-center justify-between px-4 py-4 text-sm text-shell-foreground sm:px-6">
                    <span className="text-[15px] font-semibold tracking-tight text-white">Recordant</span>
                    {/* Someone may need it to get in (W8.8, D-260). */}
                    <a href="/guide" target="_blank" rel="noreferrer" className="shell-link">Guide<span className="sr-only"> (opens in a new tab)</span></a>
                </div>
            </header>
            <main className="flex flex-1 justify-center px-4 py-12 sm:py-20">
                <div className="w-full max-w-sm">
                    <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
                    <p className="mt-1 text-sm text-muted-foreground">{description}</p>
                    <output aria-live="polite" className="block">
                        {status && (
                            <p className="mt-5 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok">
                                <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden />
                                {status}
                            </p>
                        )}
                    </output>
                    {refused && (
                        <p role="alert" className="mt-5 flex items-start gap-2 rounded-md border border-warn/25 bg-warn-soft px-4 py-3 text-sm text-warn">
                            <TriangleAlert className="mt-0.5 size-4 shrink-0" aria-hidden />
                            {refused}
                        </p>
                    )}
                    <div className="mt-6 rounded-lg border bg-card p-6">{children}</div>
                    <LanguageChoice className="mt-6 text-center" />
                </div>
            </main>
        </div>
    );
}
