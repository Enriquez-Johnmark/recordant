import { usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import ConsoleLayout from '@/layouts/ConsoleLayout';
import ShellLayout from '@/layouts/ShellLayout';
import type { SharedProps } from '@/types';

// The Account page sits in the person's own shell (D-141): staff keep the
// console's, company users get their Inbox beside it. The Inbox keeps its own
// layout until its redesign.
const companySections = [
    { label: 'Inbox', href: '/inbox' },
    { label: 'Account', href: '/account' },
];

export default function AccountLayout({ children }: { children: ReactNode }) {
    const { auth } = usePage<SharedProps>().props;
    if (auth.user?.is_staff) return <ConsoleLayout>{children}</ConsoleLayout>;

    return (
        <ShellLayout label="Recordant" tabs={companySections}>
            {children}
        </ShellLayout>
    );
}
