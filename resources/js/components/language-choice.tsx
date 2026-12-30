import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import { inFilipino } from '@/lib/language';
import type { SharedProps } from '@/types';

// Each in its own words, so that whoever needs it can read it.
const LANGUAGES = [
    { code: 'en', name: 'English' },
    { code: 'fil', name: 'Filipino' },
] as const;

/** The language of the pages (W15.9, D-253), once Filipino is offered. */
export function LanguageChoice({ className }: { className?: string }) {
    const { filipino } = usePage<SharedProps>().props;
    const [changing, setChanging] = useState(false);
    if (!filipino) return null;
    const now = inFilipino() ? 'fil' : 'en';

    function choose(language: string) {
        setChanging(true);
        // The words of a page are there from its start, so it is opened anew.
        router.post('/language', { language }, { onSuccess: () => window.location.reload(), onFinish: (visit) => setChanging(visit.completed === true) });
    }

    return (
        <fieldset disabled={changing} className={className}>
            <legend className="sr-only">Language</legend>
            <div className="inline-flex rounded-md border bg-card p-0.5">
                {LANGUAGES.map(({ code, name }) => (
                    <button key={code} type="button" lang={code} aria-pressed={code === now} onClick={() => code !== now && choose(code)}
                        className="min-h-9 cursor-pointer rounded px-3 text-sm text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring aria-pressed:cursor-default aria-pressed:bg-accent aria-pressed:font-medium aria-pressed:text-foreground">
                        {name}
                    </button>
                ))}
            </div>
        </fieldset>
    );
}
