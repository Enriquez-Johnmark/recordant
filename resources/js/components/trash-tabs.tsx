import { usePage } from '@inertiajs/react';
import { PageTabs } from '@/components/page-tabs';
import type { SharedProps } from '@/types';

const TABS = [
    { href: '/trash', label: 'In Trash' },
    { href: '/retention', label: 'Retention' },
    { href: '/disposals', label: 'Disposals' },
] as const;

/** What waits to be deleted and, for a company's admins, what no longer has to be kept (W11.1) and disposing of it (W11.3). */
export function TrashTabs({ current }: { current: (typeof TABS)[number]['href'] }) {
    const { auth } = usePage<SharedProps>().props;
    return auth.can.admin ? <PageTabs label="Trash and retention" tabs={TABS} current={current} /> : null;
}
