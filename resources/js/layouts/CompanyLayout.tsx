import { Link, usePage } from '@inertiajs/react';
import { Activity, Bell, BookUser, BriefcaseBusiness, CalendarClock, ChartNoAxesColumn, CircleUserRound, ClipboardList, FileStack, FolderTree, Gauge, Globe, Inbox, LifeBuoy, Plug, Search, Settings, Trash2, Users } from 'lucide-react';
import { type ReactNode, useEffect } from 'react';
import { toast } from 'sonner';
import { useProjectWord } from '@/components/project-parts';
import { Toaster } from '@/components/ui/sonner';
import { UploadsPanel } from '@/components/uploads-panel';
import ShellLayout from '@/layouts/ShellLayout';
import { formatTime } from '@/lib/format';
import { unreadLabel } from '@/lib/notifications';
import type { SharedProps } from '@/types';

// A company user's pages (D-142): only sections that exist, and that the
// person may use, are listed; People is for company admins (W1.4, D-145).
// Folders is for everyone: each sees the Folders they can open (W2.7), and
// a filed Document's page is reached from there (W2.13).
// So is Search, which finds what each can open (W4.6, D-204).
// So is Contacts (W6.1, D-163): who may change them is up to the page.
// So is Projects (W6.2, D-164), by the company's own word for them.
// So is Trash: each sees what they may restore (W2.10, D-155).
// Notifications has the number of what is new, for what each can open (W10.5,
// D-228).
// Requests has what someone is asked for and asked for (W10.3, D-231).
// Reports counts what each can open (W10.7, D-232).
// Document types, Activity, Usage and Company settings are for company
// admins too (W2.3, D-153, with the Link types of W6.3; W5.4, D-162; W7.2,
// D-207; W7.1, D-165).
// Connections is in Company settings for them, and here for someone else
// whose role may connect other software (W15.1, D-240).
// The company being worked in is named under the product (D-124), and
// switches company for someone in several (W1.5, D-146).
const inbox = { label: 'Inbox', href: '/inbox', icon: Inbox, also: '/scanning' };
const folders = { label: 'Folders', href: '/folders', icon: FolderTree, also: '/documents' };
const requests = { label: 'Requests', href: '/requests', icon: ClipboardList };
const search = { label: 'Search', href: '/search', icon: Search };
const contacts = { label: 'Contacts', href: '/contacts', icon: BookUser };
const reports = { label: 'Reports', href: '/reports', icon: ChartNoAxesColumn };
const trash = { label: 'Trash', href: '/trash', icon: Trash2, also: ['/retention', '/disposals'] };
const people = { label: 'People', href: '/people', icon: Users, also: '/roles' };
const documentTypes = { label: 'Document types', href: '/document-types', icon: FileStack, also: ['/link-types', '/checklists', '/packs'] };
const activity = { label: 'Activity', href: '/activity', icon: Activity };
const usage = { label: 'Usage', href: '/usage', icon: Gauge };
const settings = { label: 'Company settings', href: '/company-settings', icon: Settings, also: ['/company-export', '/personal-data', '/legal-holds', '/connections', '/scan-to-email', '/ai-help', '/support-access'] };
const connections = { label: 'Connections', href: '/connections', icon: Plug };
const portals = { label: 'Client portals', href: '/portal', icon: Globe };
const account = { label: 'Account', href: '/account', icon: CircleUserRound };

/** On every page of a company whose contract has ended (W7.3, D-200). */
function Leaving({ company, until }: { company: string; until: string }) {
    return (
        <p className="flex items-start gap-2 border-b border-warn/25 bg-warn-soft px-4 py-3 text-sm text-warn sm:px-6 lg:px-10">
            <CalendarClock className="mt-0.5 size-4 shrink-0" aria-hidden />
            <span>
                The contract of {company} has ended. Its records can be read and downloaded until {until}, but not changed. Then they are deleted.
            </span>
        </p>
    );
}

/** On every page of a company that let someone of our staff in (W9.1, D-234). */
function Visiting({ company, until }: { company: string; until: string }) {
    return (
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-b border-warn/25 bg-warn-soft px-4 py-3 text-sm text-warn sm:px-6 lg:px-10">
            <p className="flex min-w-0 basis-72 grow items-start gap-2">
                <LifeBuoy className="mt-0.5 size-4 shrink-0" aria-hidden />
                <span>You’re in {company} as support until {formatTime(until)}. You can change nothing, and its Activity log has every page you open.</span>
            </p>
            <Link href="/console/support/leave" method="post" as="button" className="font-medium underline underline-offset-4">Leave</Link>
        </div>
    );
}

export default function CompanyLayout({ bleed = false, children }: { bleed?: boolean; children: ReactNode }) {
    const { auth, errors } = usePage<SharedProps>().props;
    // Why a change was refused (src/http/middleware/leaving.rs).
    useEffect(() => {
        if (errors.leaving) toast.error(errors.leaving);
    }, [errors]);
    const { many } = useProjectWord();
    const projects = { label: many, href: '/projects', icon: BriefcaseBusiness };
    const unread = auth.company?.unread ?? 0;
    const notifications = { label: 'Notifications', href: '/notifications', icon: Bell, count: unread, counted: 'new' };
    const toFile = { ...inbox, count: auth.company?.to_file, counted: 'to file' };
    const visit = auth.company?.support_until;
    // What another company opened to them from outside (W12.2, D-250).
    const portal = auth.portal ? [portals] : [];
    const sections = visit
        ? [folders, search, contacts, projects]
        : auth.can.admin
        ? [toFile, folders, search, notifications, requests, contacts, projects, reports, trash, people, documentTypes, activity, usage, settings, ...portal, account]
        : [toFile, folders, search, notifications, requests, contacts, projects, reports, trash, ...(auth.can.connect ? [connections] : []), ...portal, account];
    return (
        <ShellLayout company={auth.company} label="Recordant" sections={sections} bleed={bleed}
            strip={unread > 0 && (
                <Link href="/notifications" className="shell-button ml-auto h-10 gap-1.5 px-3 text-sm tabular-nums">
                    <Bell className="size-5" aria-hidden /><span className="sr-only">Notifications: </span>{unreadLabel(unread)}<span className="sr-only"> new</span>
                </Link>
            )}
            notice={visit && auth.company ? <Visiting company={auth.company.name} until={visit} />
                : auth.company?.readable_until && <Leaving company={auth.company.name} until={auth.company.readable_until} />}>
            {children}
            <UploadsPanel />
            <Toaster richColors position="top-right" />
        </ShellLayout>
    );
}
