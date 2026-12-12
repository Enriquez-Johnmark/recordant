import { router } from '@inertiajs/react';
import { Building2, ChevronsUpDown } from 'lucide-react';
import { DropdownMenu } from 'radix-ui';
import type { Working } from '@/types';

/**
 * The company being worked in, at the top of the sidebar (D-142). For someone
 * in two or more companies it opens a list of the others (W1.5, D-146);
 * choosing one goes to its switch step. Arrow keys, Enter and Esc work as in
 * any menu. One company is plain text.
 */
export function CompanySwitcher({ company }: { company: Working }) {
    if (company.others.length === 0) {
        return <div className="mt-0.5 truncate text-xs">{company.name}</div>;
    }

    return (
        <DropdownMenu.Root modal={false}>
            <DropdownMenu.Trigger className="shell-button -mx-1.5 mt-0.5 flex w-[calc(100%+0.75rem)] justify-between gap-2 px-1.5 py-1 text-left text-xs data-[state=open]:bg-white/10 data-[state=open]:text-white">
                <span className="truncate">
                    {company.name}
                    <span className="sr-only">, switch company</span>
                </span>
                <ChevronsUpDown className="size-3.5 shrink-0" aria-hidden />
            </DropdownMenu.Trigger>
            <DropdownMenu.Portal>
                <DropdownMenu.Content
                    align="start"
                    sideOffset={6}
                    className="z-50 w-64 max-w-[calc(100vw-2rem)] rounded-md border bg-popover p-1 text-popover-foreground shadow-md data-[state=open]:animate-in data-[state=open]:fade-in-0 motion-reduce:animate-none"
                >
                    <DropdownMenu.Label className="px-2 pt-1.5 pb-1 text-xs text-muted-foreground">Switch to</DropdownMenu.Label>
                    {company.others.map((other) => (
                        <DropdownMenu.Item
                            key={other.id}
                            className="flex cursor-default items-center gap-2 rounded-sm px-2 py-1.5 text-sm outline-none select-none data-[highlighted]:bg-accent data-[highlighted]:text-accent-foreground"
                            onSelect={() => router.visit(`/companies/${other.id}/switch`)}
                        >
                            <Building2 className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                            <span className="truncate">{other.name}</span>
                        </DropdownMenu.Item>
                    ))}
                </DropdownMenu.Content>
            </DropdownMenu.Portal>
        </DropdownMenu.Root>
    );
}
