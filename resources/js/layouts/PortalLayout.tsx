import { usePage } from '@inertiajs/react';
import { Building2, CircleUserRound, CornerUpLeft, FolderOpen } from 'lucide-react';
import type { ReactNode } from 'react';
import { Toaster } from '@/components/ui/sonner';
import { UploadsPanel } from '@/components/uploads-panel';
import ShellLayout from '@/layouts/ShellLayout';
import type { Host } from '@/lib/portal';
import type { SharedProps } from '@/types';

// The pages of someone outside a company (W12.2, D-250). They name the
// company and nothing else of it: no section of its own pages is here.
const account = { label: 'Account', href: '/account', icon: CircleUserRound };
const portals = { label: 'Client portals', href: '/portal', icon: Building2 };

export default function PortalLayout({ host = null, children }: { host?: Host | null; children: ReactNode }) {
    const { auth } = usePage<SharedProps>().props;
    const sections = [
        ...(host ? [{ label: 'Client portal', href: `/portal/${host.id}`, icon: FolderOpen }] : []),
        ...(!host || host.others ? [portals] : []),
        // Someone who works in another company has its pages too.
        ...(auth.company ? [{ label: auth.company.name, href: '/inbox', icon: CornerUpLeft }] : []),
        account,
    ];
    return (
        <ShellLayout subtitle={host ? host.name : 'Client portal'} label="Client portal" sections={sections}>
            {children}
            <UploadsPanel />
            <Toaster richColors position="top-right" />
        </ShellLayout>
    );
}
