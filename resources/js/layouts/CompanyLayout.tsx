import { usePage } from '@inertiajs/react';
import { CircleUserRound, Inbox } from 'lucide-react';
import type { ReactNode } from 'react';
import ShellLayout from '@/layouts/ShellLayout';
import type { SharedProps } from '@/types';

// A company user's pages (D-142): only sections that exist are listed, and the
// company being worked in is named under the product (D-124).
const sections = [
    { label: 'Inbox', href: '/inbox', icon: Inbox },
    { label: 'Account', href: '/account', icon: CircleUserRound },
];

export default function CompanyLayout({ bleed = false, children }: { bleed?: boolean; children: ReactNode }) {
    const { auth } = usePage<SharedProps>().props;
    return (
        <ShellLayout subtitle={auth.company} label="Recordant" sections={sections} bleed={bleed}>
            {children}
        </ShellLayout>
    );
}
