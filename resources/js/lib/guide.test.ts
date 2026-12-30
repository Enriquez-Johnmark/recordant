import assert from 'node:assert/strict';
import { globSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { type Block, blocksOf, hrefOf, type Item, nextOf, type Span, spansOf } from './guide.ts';

const root = path.resolve(import.meta.dirname, '../../../docs/guide');
const files = globSync('*/*.md', { cwd: root });
const read = (file: string) => readFileSync(path.join(root, file), 'utf8');

const text = (said: string): Span => ({ kind: 'text', text: said });

test('a page is read into headings, paragraphs and lists, with a list inside a step', () => {
    const page = '# Send a file\n\nFor everyone.\n\n1. Choose **Inbox**.\n2. Pick one:\n   - **One**: here\n   - Two\n\n_What you should see:_ it.\n\n## If not\n\n- Ask [Ana](../first-steps/roles.md).\n';
    assert.deepEqual(blocksOf(page, 'daily-work'), [
        { kind: 'paragraph', spans: [text('For everyone.')] },
        {
            kind: 'list', ordered: true, items: [
                { spans: [text('Choose '), { kind: 'bold', text: 'Inbox' }, text('.')], items: [] },
                { spans: [text('Pick one:')], items: [{ spans: [{ kind: 'bold', text: 'One' }, text(': here')], items: [] }, { spans: [text('Two')], items: [] }] },
            ],
        },
        { kind: 'paragraph', spans: [{ kind: 'italic', text: 'What you should see:' }, text(' it.')] },
        { kind: 'heading', spans: [text('If not')] },
        { kind: 'list', ordered: false, items: [{ spans: [text('Ask '), { kind: 'link', text: 'Ana', href: '/guide/first-steps/roles' }, text('.')], items: [] }] },
    ] satisfies Block[]);
});

test('a link goes to a page of the guide and nowhere else', () => {
    assert.equal(hrefOf('sign-in.md', 'first-steps'), '/guide/first-steps/sign-in');
    for (const link of ['https://example.com', 'data:text/html,x', '../../README.md', '//example.com/a.md']) assert.throws(() => hrefOf(link, 'first-steps'), link);
});

test('markup in a page stays text, and so does a line under a word', () => {
    assert.deepEqual(spansOf('<b>x</b> and snake_case_name', 'a'), [{ kind: 'text', text: '<b>x</b> and snake_case_name' }]);
});

test('every page of the guide is written as this reads it, and its links are there', () => {
    assert.ok(files.length > 15);
    const there = new Set(files.map((file) => `/guide/${file.replace(/\.md$/, '')}`));
    const spansIn = (item: Item): Span[] => [...item.spans, ...item.items.flatMap(spansIn)];
    for (const file of files) {
        const page = read(file);
        assert.match(page, /^# \S.*\n\n/, file);
        for (const block of blocksOf(page, path.dirname(file))) {
            for (const span of block.kind === 'list' ? block.items.flatMap(spansIn) : block.spans) {
                if (span.kind === 'link') assert.ok(there.has(span.href), `${file} leads to ${span.href}, which is not there`);
                else assert.doesNotMatch(span.text, /\*\*|`|\]\(|^#|^\|/, `${file} has more Markdown than its page can show: ${span.text}`);
            }
        }
    }
});

test('each page leads to the next, also into the next part, and the last to none', () => {
    const contents = [{ slug: 'a', title: 'A', pages: [{ slug: 'one', title: 'One' }] }, { slug: 'b', title: 'B', pages: [{ slug: 'two', title: 'Two' }] }];
    assert.deepEqual(nextOf(contents, 'a', 'one'), { href: '/guide/b/two', title: 'Two' });
    assert.equal(nextOf(contents, 'b', 'two'), null);
});
