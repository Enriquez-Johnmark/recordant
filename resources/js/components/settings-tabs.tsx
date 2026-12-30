import { usePage } from '@inertiajs/react';
import type { SharedProps } from "@/types";
import { PageTabs } from '@/components/page-tabs';

const SETTINGS = { href: '/company-settings', label: 'Settings' } as const;
const EXPORT = { href: '/company-export', label: 'Export' } as const;
const PERSONAL_DATA = { href: '/personal-data', label: 'Personal data' } as const;
const SUPPORT = { href: '/support-access', label: 'Support access' } as const;
const HOLDS = { href: '/legal-holds', label: 'Legal holds' } as const;
const CONNECTIONS = { href: '/connections', label: 'Connections' } as const;
const SCANS = { href: '/scan-to-email', label: 'Scan to email' } as const;
const AI = { href: '/ai-help', label: 'AI help' } as const;
const TABS = [SETTINGS, EXPORT, PERSONAL_DATA, HOLDS, CONNECTIONS, SCANS, AI, SUPPORT];

/** The company's settings and, for whoever may export, all of its records (W9.6) what it holds of one person (W11.4), what nobody may delete for now (W11.2), the software that works here (W15.1), the address for scans (W10.4), what is sent to AI (W14.1), and letting our staff in (W9.1). */
export function SettingsTabs({ current }: { current: (typeof TABS)[number]['href'] }) {
    const { auth, scan_to_email: scans, ai_help: ai } = usePage<SharedProps>().props;
    const tabs = TABS.filter((tab) => (auth.can.export || (tab !== EXPORT && tab !== PERSONAL_DATA)) && (scans || tab !== SCANS) && (ai || tab !== AI));
    return <PageTabs label="Company settings" tabs={tabs} current={current} />;
}
