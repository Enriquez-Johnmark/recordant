import { PageTabs } from '@/components/page-tabs';

const TABS = [
    { href: '/people', label: 'People' },
    { href: '/people/outside', label: 'Outside' },
    { href: '/roles', label: 'Roles' },
] as const;

/** People, those outside with the client portal (W12.2), and the roles people have (W7.1). */
export function PeopleTabs({ current }: { current: (typeof TABS)[number]['href'] }) {
    return <PageTabs label="People and roles" tabs={TABS} current={current} />;
}
