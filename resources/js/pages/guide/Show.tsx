import { Head, Link } from '@inertiajs/react';
import { ArrowLeft, ArrowRight } from 'lucide-react';
import type { ReactNode } from 'react';
import { GuideContents, GuideFrame } from '@/components/guide-frame';
import { type Block, blocksOf, type Item, type Listed, nextOf, type Span } from '@/lib/guide';

type Props = { contents: Listed[]; part: string; page: string; text: string };

const link = 'rounded-sm underline underline-offset-4 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring';

export default function Show({ contents, part, page, text }: Props) {
    const title = contents.find((one) => one.slug === part)?.pages.find((one) => one.slug === page)?.title ?? '';
    const next = nextOf(contents, part, page);
    return (
        <GuideFrame>
            <Head title={title} />
            <div className="mx-auto max-w-6xl gap-12 px-4 py-8 sm:px-6 lg:grid lg:grid-cols-[15rem_minmax(0,1fr)]">
                <nav aria-label="Guide" className="hidden lg:sticky lg:top-8 lg:block lg:max-h-[calc(100vh-4rem)] lg:self-start lg:overflow-y-auto">
                    <GuideContents contents={contents} here={`/guide/${part}/${page}`} className="space-y-6" />
                </nav>
                <main className="min-w-0">
                    <Link href="/guide" className={`${link} mb-4 inline-flex items-center gap-1.5 text-sm lg:hidden`}><ArrowLeft className="size-4" aria-hidden />All pages</Link>
                    {/* The texts are in English until Filipino is offered (D-260). */}
                    <article lang="en" className="max-w-prose text-base leading-relaxed">
                        <h1 className="text-2xl font-semibold tracking-tight text-balance">{title}</h1>
                        {blocksOf(text, part).map((block, at) => <Part key={at} block={block} />)}
                    </article>
                    {next && (
                        <p className="mt-10 max-w-prose border-t pt-5 text-sm">
                            <span className="text-muted-foreground">Next: </span>
                            <Link href={next.href} lang="en" className={`${link} inline-flex items-center gap-1.5`}>{next.title}<ArrowRight className="size-4" aria-hidden /></Link>
                        </p>
                    )}
                </main>
            </div>
        </GuideFrame>
    );
}

function Part({ block }: { block: Block }) {
    if (block.kind === 'heading') return <h2 className="mt-8 text-base font-semibold"><Said spans={block.spans} /></h2>;
    if (block.kind === 'list') return <Items ordered={block.ordered} items={block.items} className="mt-3" />;
    return <p className="mt-3"><Said spans={block.spans} /></p>;
}

function Items({ ordered, items, className }: { ordered: boolean; items: Item[]; className: string }) {
    const List = ordered ? 'ol' : 'ul';
    return (
        <List className={`${className} space-y-2 pl-6 marker:text-muted-foreground ${ordered ? 'list-decimal' : 'list-disc'}`}>
            {items.map((item, at) => (
                <li key={at} className="pl-1">
                    <Said spans={item.spans} />
                    {item.items.length > 0 && <Items ordered={false} items={item.items} className="mt-2" />}
                </li>
            ))}
        </List>
    );
}

function Said({ spans }: { spans: Span[] }): ReactNode {
    return spans.map((span, at) => {
        if (span.kind === 'link') return <Link key={at} href={span.href} className={link}>{span.text}</Link>;
        if (span.kind === 'bold') return <strong key={at} className="font-semibold">{span.text}</strong>;
        return span.kind === 'italic' ? <em key={at}>{span.text}</em> : span.text;
    });
}
