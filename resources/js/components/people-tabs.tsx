import { PageTabs } from '@/components/page-tabs';

const TABS = [
    { href: '/people', label: 'People' },
    { href: '/roles', label: 'Roles' },
] as const;

/** People and the roles they have (W7.1). */
export function PeopleTabs({ current }: { current: (typeof TABS)[number]['href'] }) {
    return <PageTabs label="People and roles" tabs={TABS} current={current} />;
}
