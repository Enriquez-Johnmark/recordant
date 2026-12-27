import { usePage } from '@inertiajs/react';
import type { SharedProps } from "@/types";
import { PageTabs } from '@/components/page-tabs';

const SETTINGS = { href: '/company-settings', label: 'Settings' } as const;
const EXPORT = { href: '/company-export', label: 'Export' } as const;

/** The company's settings and, for whoever may export, all of its records (W9.6). */
export function SettingsTabs({ current }: { current: typeof SETTINGS.href | typeof EXPORT.href }) {
    const { auth } = usePage<SharedProps>().props;
    return auth.can.export ? <PageTabs label="Company settings" tabs={[SETTINGS, EXPORT]} current={current} /> : null;
}
