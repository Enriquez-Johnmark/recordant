import { Head } from '@inertiajs/react';

export default function Error({ status, message }: { status: number; message: string }) {
    return (
        <>
            <Head title={String(status)} />
            <main className="flex min-h-screen flex-col items-center justify-center gap-2 p-6">
                <h1 className="text-4xl font-semibold">{status}</h1>
                <p className="text-muted-foreground">{message}</p>
            </main>
        </>
    );
}
