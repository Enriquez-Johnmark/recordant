import { Head, Link, usePage } from '@inertiajs/react';
import type { SharedProps } from '@/types';

export default function Inbox() {
    const { auth } = usePage<SharedProps>().props;
    return (
        <main className="p-6">
            <Head title="Inbox" />
            <h1 className="text-2xl font-semibold">Inbox</h1>
            <p className="text-muted-foreground">Signed in as {auth.user?.email}.</p>
            <Link href="/logout" method="post" as="button" className="mt-4 underline">Sign out</Link>
        </main>
    );
}
