import { Link, usePage } from '@inertiajs/react';
import { BookOpen, LogOut, Menu, X } from 'lucide-react';
import { Dialog as DialogPrimitive } from 'radix-ui';
import { type ReactNode, useState } from 'react';
import { CompanySwitcher } from '@/components/company-switcher';
import { type Section, SideNav } from '@/components/side-nav';
import { cn } from '@/lib/utils';
import type { SharedProps, Working } from '@/types';

// The shell (D-139, D-142): a sidebar in the shell colour holds navigation,
// the person's name (their Account page) and Sign out. Below 1024px it folds
// into a strip with a Menu button that opens it as a panel.

// Under the product name: the company being worked in, which is also the
// company switcher (W1.5, D-146), or a plain subtitle such as the console's.
type Props = {
    subtitle?: string | null | undefined;
    company?: Working | null | undefined;
    label: string;
    sections: Section[];
    /** The page fills the window and scrolls inside itself, like the Inbox. */
    bleed?: boolean;
    /** At the end of the strip on a phone, where the sidebar is folded away. */
    strip?: ReactNode;
    /** One line above every page, across its whole width. */
    notice?: ReactNode;
    children: ReactNode;
};

function SidebarBody({ subtitle, company, label, sections, floating = false }: Omit<Props, 'children' | 'bleed' | 'notice' | 'strip'> & { floating?: boolean }) {
    const page = usePage<SharedProps>();
    const { auth } = page.props;

    return (
        <div className="flex h-full flex-col">
            <div className="shrink-0 px-5 pt-5 pb-4 leading-tight">
                <div className="text-[15px] font-semibold tracking-tight text-white">Recordant</div>
                {company ? <CompanySwitcher company={company} /> : subtitle && <div className="mt-0.5 truncate text-xs">{subtitle}</div>}
            </div>
            <SideNav label={label} sections={sections} current={page.url} floating={floating} />
            <div className="mt-auto shrink-0 border-t border-white/10 px-5 py-4 text-sm">
                <Link href="/account" className="shell-link block truncate" aria-label={`Account of ${auth.user?.name ?? ''}`.trim()}>
                    {auth.user?.name}
                </Link>
                <div className="mt-2 flex items-center justify-between gap-3">
                    <Link href="/logout" method="post" as="button" className="shell-link inline-flex items-center gap-1.5">
                        <LogOut className="size-3.5" aria-hidden /> Sign out
                    </Link>
                    {/* Beside their work, which stays as it is (W8.8, D-260). */}
                    <a href="/guide" target="_blank" rel="noreferrer" className="shell-link inline-flex items-center gap-1.5">
                        <BookOpen className="size-3.5" aria-hidden /> Guide<span className="sr-only"> (opens in a new tab)</span>
                    </a>
                </div>
            </div>
        </div>
    );
}

export default function ShellLayout({ subtitle, company, label, sections, bleed = false, strip, notice, children }: Props) {
    const [open, setOpen] = useState(false);

    return (
        <div className="min-h-screen bg-background lg:flex">
            <div className="sticky top-0 z-30 flex h-14 items-center gap-2 bg-shell px-2 text-shell-foreground lg:hidden">
                <DialogPrimitive.Root open={open} onOpenChange={setOpen}>
                    <DialogPrimitive.Trigger className="shell-button size-10" aria-label="Menu">
                        <Menu className="size-5" aria-hidden />
                    </DialogPrimitive.Trigger>
                    <DialogPrimitive.Portal>
                        <DialogPrimitive.Overlay className="fixed inset-0 z-40 bg-foreground/40 data-[state=open]:animate-in data-[state=open]:fade-in-0 motion-reduce:animate-none" />
                        <DialogPrimitive.Content className="fixed inset-y-0 left-0 z-50 w-72 max-w-[85vw] bg-shell text-shell-foreground shadow-xl outline-none data-[state=open]:animate-in data-[state=open]:slide-in-from-left motion-reduce:animate-none">
                            <DialogPrimitive.Title className="sr-only">Menu</DialogPrimitive.Title>
                            <DialogPrimitive.Description className="sr-only">Sections, your account and Sign out.</DialogPrimitive.Description>
                            <DialogPrimitive.Close className="shell-button absolute top-3 right-3 size-9" aria-label="Close menu">
                                <X className="size-5" aria-hidden />
                            </DialogPrimitive.Close>
                            <SidebarBody subtitle={subtitle} company={company} label={label} sections={sections} floating />
                        </DialogPrimitive.Content>
                    </DialogPrimitive.Portal>
                </DialogPrimitive.Root>
                <span className="text-[15px] font-semibold tracking-tight text-white">Recordant</span>
                {strip}
            </div>

            <aside className="sticky top-0 hidden h-screen w-60 shrink-0 bg-shell text-shell-foreground lg:block">
                <SidebarBody subtitle={subtitle} company={company} label={label} sections={sections} />
            </aside>

            <main className={cn('min-w-0 flex-1', bleed && 'flex h-[calc(100dvh-3.5rem)] flex-col lg:h-screen')}>
                {notice}
                {bleed ? children : <div className="mx-auto max-w-6xl px-4 py-8 sm:px-6 lg:px-10">{children}</div>}
            </main>
        </div>
    );
}
