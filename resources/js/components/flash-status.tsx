import { usePage } from '@inertiajs/react';
import { CircleCheck } from 'lucide-react';

/** What was just done, said once above the page's content. */
export function FlashStatus() {
    const flash = usePage().flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;
    return (
        <output aria-live="polite" className="block">
            {status && (
                <p className="mt-6 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok">
                    <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden />
                    <span className="min-w-0 break-words">{status}</span>
                </p>
            )}
        </output>
    );
}
