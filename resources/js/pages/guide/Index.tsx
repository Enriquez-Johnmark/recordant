import { Head } from '@inertiajs/react';
import { GuideContents, GuideFrame } from '@/components/guide-frame';
import type { Listed } from '@/lib/guide';

export default function Index({ contents }: { contents: Listed[] }) {
    return (
        <GuideFrame>
            <Head title="Guide" />
            <main className="mx-auto max-w-6xl px-4 py-8 sm:px-6">
                <h1 className="text-2xl font-semibold tracking-tight">Guide</h1>
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">How to do each task in Recordant, one short page for each.</p>
                <GuideContents contents={contents} className="mt-8 grid gap-x-12 gap-y-8 sm:grid-cols-2" />
            </main>
        </GuideFrame>
    );
}
