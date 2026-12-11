import { Link } from '@inertiajs/react';

export type IndexTab = { label: string; href: string };

/**
 * The signature touch (D-139): the current section is a folder's index tab
 * that joins the page below it. Used in navigation only, nowhere else.
 */
export function IndexTabs({ label, tabs, current }: { label: string; tabs: IndexTab[]; current: string }) {
    return (
        <nav aria-label={label} className="flex items-end gap-1">
            {tabs.map((tab) => (
                <Link
                    key={tab.href}
                    href={tab.href}
                    className="index-tab"
                    aria-current={current === tab.href || current.startsWith(`${tab.href}/`) || current.startsWith(`${tab.href}?`) ? 'page' : undefined}
                >
                    {tab.label}
                </Link>
            ))}
        </nav>
    );
}
