import { Head } from '@inertiajs/react';
import { Button } from '@/components/ui/button';

/** The same words for a page that is not there and one this person cannot open (D-056). */
const WORDS: Record<number, string> = {
    403: 'You cannot do this. Ask someone who manages it.',
    404: 'This page is not here, or you cannot open it.',
};

/** The server sends one prop, `error`, with every error page. */
export default function Error({ error }: { error: { status: number; message: string } }) {
    return (
        <>
            <Head title={error.message} />
            <main className="flex min-h-screen flex-col items-center justify-center gap-2 p-6 text-center">
                <h1 className="text-2xl font-semibold tracking-tight">{error.message}</h1>
                <p className="text-sm text-muted-foreground">{WORDS[error.status] ?? 'Try again in a moment.'}</p>
                <p className="text-xs text-muted-foreground tabular-nums">Error {error.status}</p>
                {/* A full load: the page that failed may be out of date. */}
                <Button asChild variant="outline" className="mt-4"><a href="/">Go to the start page</a></Button>
            </main>
        </>
    );
}
