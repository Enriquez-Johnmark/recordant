import type { ReactNode } from 'react';
import ShellLayout from '@/layouts/ShellLayout';

// The staff console (W1.1, D-139), and the Account page for staff (D-141).
export const consoleSections = [
    { label: 'Companies', href: '/console' },
    { label: 'Account', href: '/account' },
];

export default function ConsoleLayout({ children }: { children: ReactNode }) {
    return (
        <ShellLayout subtitle="Staff console" label="Staff console" tabs={consoleSections}>
            {children}
        </ShellLayout>
    );
}
