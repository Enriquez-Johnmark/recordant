import { usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import CompanyLayout from '@/layouts/CompanyLayout';
import ConsoleLayout from '@/layouts/ConsoleLayout';
import PortalLayout from '@/layouts/PortalLayout';
import type { SharedProps } from '@/types';

// The Account page sits in the person's own shell (D-141, D-142).
export default function AccountLayout({ children }: { children: ReactNode }) {
    const { auth } = usePage<SharedProps>().props;
    if (auth.user?.is_staff) return <ConsoleLayout>{children}</ConsoleLayout>;
    if (!auth.company && auth.portal) return <PortalLayout>{children}</PortalLayout>;
    return <CompanyLayout>{children}</CompanyLayout>;
}
