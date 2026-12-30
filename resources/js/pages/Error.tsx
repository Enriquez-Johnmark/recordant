import { Head } from '@inertiajs/react';
import { Button } from '@/components/ui/button';

/** The same words for a page that is not there and one this person cannot open (D-056). */
const WORDS: Record<number, string> = {
    403: 'You cannot do this. Ask someone who manages it.',
    404: 'This page is not here, or you cannot open it.',
};

/** The server sends one prop, `error`, with every error page. */
export default function Error({ error }: { error: { status: number; message: string } }) {
    // Why someone may not do it is the heading already; only the framework's
    // own word for it says too little.
    const words = error.status === 403 && error.message !== 'Forbidden' ? null : WORDS[error.status] ?? 'Try again in a moment.';
    return (
        <>
            <Head title={error.message} />
            <main className="flex min-h-screen flex-col items-center justify-center gap-2 p-6 text-center">
                <h1 className="text-2xl font-semibold tracking-tight">{error.message}</h1>
                {words && <p className="text-sm text-muted-foreground">{words}</p>}
                <p className="text-xs text-muted-foreground tabular-nums">Error {error.status}</p>
                {/* A full load: the page that failed may be out of date. */}
                <Button asChild variant="outline" className="mt-4"><a href="/">Go to the start page</a></Button>
            </main>
        </>
    );
}
