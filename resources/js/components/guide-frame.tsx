// The frame of the guide's pages (W8.8, D-260). It has none of the company's
// sections: whoever reads it may not have signed in, and someone who has
// opened it beside their work.
import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';
import type { Listed } from '@/lib/guide';
import { cn } from '@/lib/utils';

export function GuideFrame({ children }: { children: ReactNode }) {
    return (
        <div className="min-h-screen bg-background">
            <header className="bg-shell text-shell-foreground">
                <div className="mx-auto flex max-w-6xl items-center gap-5 px-4 py-4 text-sm sm:px-6">
                    <a href="/" className="shell-link text-[15px] font-semibold tracking-tight text-white">Recordant</a>
                    <Link href="/guide" className="shell-link">Guide</Link>
                </div>
            </header>
            {children}
        </div>
    );
}

/** The names of the pages, by part. The texts are in English for now. */
export function GuideContents({ contents, here, className }: { contents: Listed[]; here?: string; className?: string }) {
    return (
        <div lang="en" className={className}>
            {contents.map((part) => (
                <section key={part.slug} aria-labelledby={`part-${part.slug}`}>
                    <h2 id={`part-${part.slug}`} className="text-base font-semibold">{part.title}</h2>
                    <ul className="mt-2">
                        {part.pages.map((page) => {
                            const href = `/guide/${part.slug}/${page.slug}`;
                            return (
                                <li key={href}>
                                    <Link href={href} aria-current={href === here ? 'page' : undefined}
                                        className={cn('inline-block rounded-sm py-1.5 text-sm hover:underline hover:underline-offset-4 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring aria-[current=page]:font-medium aria-[current=page]:text-foreground',
                                            here ? 'text-muted-foreground hover:text-foreground' : 'text-primary')}>
                                        {page.title}
                                    </Link>
                                </li>
                            );
                        })}
                    </ul>
                </section>
            ))}
        </div>
    );
}
