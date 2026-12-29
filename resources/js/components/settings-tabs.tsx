import { usePage } from '@inertiajs/react';
import type { SharedProps } from "@/types";
import { PageTabs } from '@/components/page-tabs';

const SETTINGS = { href: '/company-settings', label: 'Settings' } as const;
const EXPORT = { href: '/company-export', label: 'Export' } as const;
const PERSONAL_DATA = { href: '/personal-data', label: 'Personal data' } as const;
const SUPPORT = { href: '/support-access', label: 'Support access' } as const;
const HOLDS = { href: '/legal-holds', label: 'Legal holds' } as const;
const CONNECTIONS = { href: '/connections', label: 'Connections' } as const;
const TABS = [SETTINGS, EXPORT, PERSONAL_DATA, HOLDS, CONNECTIONS, SUPPORT];

/** The company's settings and, for whoever may export, all of its records (W9.6) what it holds of one person (W11.4), what nobody may delete for now (W11.2), the software that works here (W15.1), and letting our staff in (W9.1). */
export function SettingsTabs({ current }: { current: (typeof TABS)[number]['href'] }) {
    const { auth } = usePage<SharedProps>().props;
    return <PageTabs label="Company settings" tabs={auth.can.export ? TABS : [SETTINGS, HOLDS, CONNECTIONS, SUPPORT]} current={current} />;
}
