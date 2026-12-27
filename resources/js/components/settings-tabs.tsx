import { usePage } from '@inertiajs/react';
import type { SharedProps } from "@/types";
import { PageTabs } from '@/components/page-tabs';

const SETTINGS = { href: '/company-settings', label: 'Settings' } as const;
const EXPORT = { href: '/company-export', label: 'Export' } as const;
const PERSONAL_DATA = { href: '/personal-data', label: 'Personal data' } as const;
const TABS = [SETTINGS, EXPORT, PERSONAL_DATA];

/** The company's settings and, for whoever may export, all of its records (W9.6) and what it holds of one person (W11.4). */
export function SettingsTabs({ current }: { current: (typeof TABS)[number]['href'] }) {
    const { auth } = usePage<SharedProps>().props;
    return auth.can.export ? <PageTabs label="Company settings" tabs={TABS} current={current} /> : null;
}
