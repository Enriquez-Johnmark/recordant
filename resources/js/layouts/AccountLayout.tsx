import { usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import CompanyLayout from '@/layouts/CompanyLayout';
import ConsoleLayout from '@/layouts/ConsoleLayout';
import type { SharedProps } from '@/types';

// The Account page sits in the person's own shell (D-141, D-142).
export default function AccountLayout({ children }: { children: ReactNode }) {
    const { auth } = usePage<SharedProps>().props;
    return auth.user?.is_staff ? <ConsoleLayout>{children}</ConsoleLayout> : <CompanyLayout>{children}</CompanyLayout>;
}
