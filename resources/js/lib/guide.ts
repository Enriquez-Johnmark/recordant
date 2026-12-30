// The guide's pages (W8.8, D-260) are written in Markdown, and only in the
// part of it that docs/guide/README.md names. This reads that part and no
// more: what it does not know stays as it was typed, and nothing in a page
// can become markup of its own.

export type Listed = { slug: string; title: string; pages: { slug: string; title: string }[] };

export type Span = { kind: 'text' | 'bold' | 'italic'; text: string } | { kind: 'link'; text: string; href: string };
export type Item = { spans: Span[]; items: Item[] };
export type Block =
    | { kind: 'heading' | 'paragraph'; spans: Span[] }
    | { kind: 'list'; ordered: boolean; items: Item[] };

/** Where a link of a page in `part` goes: to another page of the guide. */
export function hrefOf(link: string, part: string): string {
    const [, folder = part, page] = /^(?:\.\.\/([a-z-]+)\/)?([a-z-]+)\.md$/.exec(link) ?? [];
    if (!page) throw new Error(`not a page of the guide: ${link}`);
    return `/guide/${folder}/${page}`;
}

export function spansOf(text: string, part: string): Span[] {
    const spans: Span[] = [];
    let from = 0;
    for (const found of text.matchAll(/\*\*([^*]+)\*\*|(?<!\w)_([^_]+)_(?!\w)|\[([^\]]+)\]\(([^)]+)\)/g)) {
        if (found.index > from) spans.push({ kind: 'text', text: text.slice(from, found.index) });
        const [whole, bold, italic, name, link] = found;
        if (bold !== undefined) spans.push({ kind: 'bold', text: bold });
        else if (italic !== undefined) spans.push({ kind: 'italic', text: italic });
        else spans.push({ kind: 'link', text: name ?? '', href: hrefOf(link ?? '', part) });
        from = found.index + whole.length;
    }
    if (from < text.length) spans.push({ kind: 'text', text: text.slice(from) });
    return spans;
}

/** Everything of a page under its title. */
export function blocksOf(text: string, part: string): Block[] {
    const blocks: Block[] = [];
    let open = false;
    for (const line of text.split('\n').slice(1)) {
        const said = line.trim();
        const last = blocks.at(-1);
        const item = /^( *)(?:\d+\.|-) (.+)$/.exec(line);
        if (said === '') {
            open = false;
        } else if (item) {
            const one = { spans: spansOf(item[2] ?? '', part), items: [] };
            const ordered = !said.startsWith('-');
            const list = last?.kind === 'list' && open ? last : null;
            const above = item[1] ? list?.items.at(-1) : undefined;
            if (above) above.items.push(one);
            else if (list?.ordered === ordered) list.items.push(one);
            else blocks.push({ kind: 'list', ordered, items: [one] });
            open = true;
        } else if (said.startsWith('## ')) {
            blocks.push({ kind: 'heading', spans: spansOf(said.slice(3), part) });
            open = false;
        } else {
            blocks.push({ kind: 'paragraph', spans: spansOf(said, part) });
            open = false;
        }
    }
    return blocks;
}

/** The page that is read after this one. */
export function nextOf(contents: Listed[], part: string, page: string): { href: string; title: string } | null {
    const all = contents.flatMap((one) => one.pages.map(({ slug, title }) => ({ href: `/guide/${one.slug}/${slug}`, title })));
    return all[all.findIndex(({ href }) => href === `/guide/${part}/${page}`) + 1] ?? null;
}
