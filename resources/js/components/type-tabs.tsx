import { PageTabs } from '@/components/page-tabs';

const TABS = [
    { href: '/document-types', label: 'Document types' },
    { href: '/link-types', label: 'Link types' },
    { href: '/checklists', label: 'Checklists' },
    { href: '/packs', label: 'Industry packs' },
] as const;

/** What a Document is, and how it belongs to a Contact or Project (W2.3, W6.3), and
 * which types one should have (W10.3), and what a pack adds of them (W13.1). */
export function TypeTabs({ current }: { current: (typeof TABS)[number]['href'] }) {
    return <PageTabs label="Types" tabs={TABS} current={current} />;
}
