import { Head, Link, usePage, usePoll } from '@inertiajs/react';
import { Inbox as InboxIcon } from 'lucide-react';
import { useEffect } from 'react';
import { toast } from 'sonner';
import { FilingPanel } from '@/components/filing-panel';
import { HeldFiles } from '@/components/held-files';
import { Badge } from '@/components/ui/badge';
import { UploadButton } from '@/components/upload-button';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatSize, formatTime } from '@/lib/format';
import type { LinkType } from '@/lib/links';
import { signatureSaid } from '@/lib/signatures';
import { uncheckedLine } from '@/lib/unchecked';
import { cn } from '@/lib/utils';
import type { DocumentType, FolderChoice, HeldFile, InboxItem, SuggestedFolders } from '@/types';

type Props = {
    company: string;
    items: InboxItem[];
    held: HeldFile[];
    waiting: number;
    selected: string | null;
    document_types: DocumentType[];
    folders: FolderChoice[];
    suggested_folders: SuggestedFolders;
    link_types: LinkType[];
};

const STATE: Record<InboxItem['status'], { label: string; variant: 'default' | 'secondary' | 'outline' | 'destructive' }> = {
    uploading: { label: 'Uploading', variant: 'outline' },
    quarantined: { label: 'Security check', variant: 'secondary' },
    held: { label: 'Held', variant: 'outline' },
    clean: { label: 'Ready', variant: 'default' },
    rejected: { label: 'Rejected', variant: 'destructive' },
};

function extension(name: string) {
    return (name.split('.').pop() ?? '').slice(0, 4).toUpperCase();
}

export default function Inbox({ items, held, waiting, selected, document_types, folders, suggested_folders, link_types }: Props) {
    const flash = usePage().flash as { toast?: string } | undefined;
    const current = items.find((item) => item.id === selected) ?? null;
    // The reference number in a code on it comes a moment after the check (W14.5).
    const checking = items.some((item) => item.status === 'quarantined' || item.found.coming);

    // While a file is in its security check, refresh the list every 2 seconds.
    const { start, stop } = usePoll(2000, { only: ['items', 'held', 'waiting', 'selected'] }, { autoStart: false });
    useEffect(() => {
        if (checking) start();
        else stop();
        return stop;
    }, [checking, start, stop]);

    useEffect(() => {
        if (flash?.toast) toast.success(flash.toast);
    }, [flash]);

    return (
        <CompanyLayout bleed>
            <Head title="Inbox" />
            {/* At the top: at the bottom it covers the next item's File document button. */}
            <div className="flex min-h-0 flex-1">
                <section className="flex w-full max-w-md flex-col border-r bg-background">
                    <header className="space-y-3 border-b p-5">
                        <div>
                            <h1 className="text-xl font-semibold">Inbox</h1>
                            <p className="text-sm text-muted-foreground">Captured files waiting to be filed. Only you can see the files you captured.</p>
                        </div>
                        <UploadButton />
                        <p className="text-sm"><Link href="/scanning" className="text-primary underline underline-offset-4">How to scan paper</Link></p>
                        <p className="text-sm text-muted-foreground">{waiting} waiting · oldest first</p>
                    </header>
                    <div className="flex-1 overflow-y-auto">
                    <HeldFiles files={held} />
                    <ul aria-label="Inbox items">
                        {items.length === 0 && held.length === 0 && (
                            <li className="flex flex-col items-center gap-2 p-10 text-center text-sm text-muted-foreground">
                                <InboxIcon className="size-8" />
                                Nothing waiting. Upload files to start.
                            </li>
                        )}
                        {items.map((item) => {
                            const state = STATE[item.status];
                            const body = (
                                <div className="flex gap-3">
                                    <span className="flex h-10 w-9 shrink-0 items-center justify-center rounded border bg-muted text-[10px] font-semibold text-muted-foreground">
                                        {extension(item.filename)}
                                    </span>
                                    <div className="min-w-0 flex-1 space-y-1">
                                        <div className="flex items-center justify-between gap-2">
                                            <span className="truncate text-sm font-medium">{item.filename}</span>
                                            <Badge variant={state.variant}>{state.label}</Badge>
                                        </div>
                                        <p className="truncate text-xs text-muted-foreground">
                                            Upload · {item.uploader} · {formatTime(item.created_at)} · {formatSize(item.size_bytes)}
                                            {item.status === 'quarantined' && (item.slow ? ' · takes longer than usual' : ' · usually under a minute')}
                                        </p>
                                        {item.signature && <p className={cn('text-xs', signatureSaid(item.signature).careful ? 'text-warn' : 'text-muted-foreground')}>{signatureSaid(item.signature).line}</p>}
                                        {item.unchecked && <p className="text-xs text-warn">{uncheckedLine(item.unchecked)}</p>}
                                        {item.hard_to_read && <p className="text-xs text-warn">Hard to read, so search will miss words. Scan it again if you still have the paper.</p>}
                                        {item.same.length > 0 && <p className="text-xs text-muted-foreground">Already in Recordant</p>}
                                        {item.reject_reason && <p className={cn('text-xs', item.status === 'held' ? 'text-warn' : 'text-destructive')}>{item.reject_reason}</p>}
                                    </div>
                                </div>
                            );
                            return (
                                <li key={item.id} className="border-b">
                                    {item.status === 'clean' ? (
                                        <Link href={`/inbox?item=${item.id}`} preserveScroll preserveState
                                            className={cn('block p-4 hover:bg-muted/60', item.id === selected && 'bg-muted')}
                                            aria-current={item.id === selected ? 'true' : undefined}>
                                            {body}
                                        </Link>
                                    ) : (
                                        <div className="p-4">{body}</div>
                                    )}
                                </li>
                            );
                        })}
                    </ul>
                    </div>
                </section>
                <section className="hidden min-w-0 flex-1 bg-background lg:block">
                    {current ? (
                        <FilingPanel key={current.id} item={current} types={document_types} linkTypes={link_types} folders={folders} suggested={suggested_folders} />
                    ) : (
                        <div className="flex h-full items-center justify-center p-10 text-sm text-muted-foreground">
                            Select a ready item to file it.
                        </div>
                    )}
                </section>
            </div>
        </CompanyLayout>
    );
}
