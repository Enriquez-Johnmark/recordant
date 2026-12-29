import { Building2, CircleUserRound, LifeBuoy, Package, SearchIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import ShellLayout from '@/layouts/ShellLayout';

// The staff console (W1.1, D-139), and the Account page for staff (D-141).
const sections = [
    { label: 'Companies', href: '/console', icon: Building2 },
    { label: 'Search', href: '/console/search', icon: SearchIcon },
    // Building industry packs (W13.1, D-238).
    { label: 'Industry packs', href: '/console/packs', icon: Package },
    // Being let into a company by its admins (W9.1, D-234).
    { label: 'Support access', href: '/console/support', icon: LifeBuoy },
    { label: 'Account', href: '/account', icon: CircleUserRound },
];

export default function ConsoleLayout({ children }: { children: ReactNode }) {
    return (
        <ShellLayout subtitle="Staff console" label="Staff console" sections={sections}>
            {children}
        </ShellLayout>
    );
}
