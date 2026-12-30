import { Head, Link, router, usePage } from '@inertiajs/react';
import { ArrowLeft, Inbox as InboxIcon } from 'lucide-react';
import { useEffect, useState, useSyncExternalStore } from 'react';
import { toast } from 'sonner';
import { FilingPanel } from '@/components/filing-panel';
import { HeldFiles } from '@/components/held-files';
import { Badge } from '@/components/ui/badge';
import { SplitScan } from '@/components/split-scan';
import { TakenOut } from '@/components/taken-out';
import { Button } from '@/components/ui/button';
import { UploadButton } from '@/components/upload-button';
import { VersionPreview } from '@/components/version-preview';
import CompanyLayout from '@/layouts/CompanyLayout';
import { useAsking } from '@/lib/asking';
import { formatCount, formatSize, formatTime } from '@/lib/format';
import type { LinkType } from '@/lib/links';
import type { Reading } from '@/lib/proposals';
import { signatureSaid } from '@/lib/signatures';
import { uncheckedLine } from '@/lib/unchecked';
import { cn } from '@/lib/utils';
import type { AsideItem, DocumentType, FolderChoice, HeldFile, InboxItem, SharedProps, SuggestedFolders } from '@/types';

type Props = {
    company: string;
    items: InboxItem[];
    held: HeldFile[];
    waiting: number;
    /** How many of them can be filed now. */
    ready: number;
    /** What was taken out and can be put back (W3.7). */
    aside: AsideItem[];
    selected: string | null;
    /** The item was asked for, not only the first of the list. */
    chosen: boolean;
    /** What AI read of the one that is open (W14.2). */
    reading: Reading | null;
    document_types: DocumentType[];
    folders: FolderChoice[];
    suggested_folders: SuggestedFolders;
    link_types: LinkType[];
    /** Whether the page of upload links has something for them (W12.3). */
    upload_links: boolean;
    /** How many emails wait for an admin (W10.4). */
    emails_held: number;
};

const STATE: Record<InboxItem['status'], { label: string; variant: 'default' | 'secondary' | 'outline' | 'destructive' }> = {
    uploading: { label: 'Uploading', variant: 'outline' },
    quarantined: { label: 'Security check', variant: 'secondary' },
    held: { label: 'Held', variant: 'outline' },
    clean: { label: 'Ready', variant: 'default' },
    rejected: { label: 'Rejected', variant: 'destructive' },
};

function cameFrom({ answers, sent_through, by_email, uploader }: InboxItem) {
    if (answers) return `Client portal · ${answers.from}`;
    if (by_email) return `Email · ${by_email}`;
    return sent_through ? `Upload link · ${sent_through}` : `Upload · ${uploader}`;
}

function extension(name: string) {
    return (name.split('.').pop() ?? '').slice(0, 4).toUpperCase();
}

export default function Inbox({ items, held, waiting, ready, aside, selected, chosen, document_types, folders, suggested_folders, link_types, reading, upload_links, emails_held: emailsHeld }: Props) {
    const { auth } = usePage<SharedProps>().props;
    const flash = usePage().flash as { toast?: string } | undefined;
    const current = items.find((item) => item.id === selected) ?? null;
    // The reference number in a code on it comes a moment after the check (W14.5).
    const checking = items.some((item) => item.status === 'quarantined' || item.found.coming);

    // While a file is in its security check, refresh the list every 2 seconds.
    const { start, stop } = useAsking(2000, ['items', 'held', 'waiting', 'ready', 'selected', 'chosen', 'reading', 'auth']);
    useEffect(() => {
        if (checking) start();
        else stop();
        return stop;
    }, [checking, start, stop]);

    // On a phone an item is a page of its own; from 1024px it is beside the list.
    const alone = chosen && current !== null;
    const wide = useWide();
    const [asked, setAsked] = useState(false);
    const shown = wide || asked;
    // The scan whose split is being checked, in place of its form (W14.4).
    const [split, setSplit] = useState<string | null>(null);
    const splitting = current?.can_split === true && split === current.id;

    useEffect(() => {
        if (flash?.toast) toast.success(flash.toast);
    }, [flash]);

    return (
        <CompanyLayout bleed>
            <Head title="Inbox" />
            {/* At the top: at the bottom it covers the next item's File document button. */}
            <div className="flex min-h-0 flex-1">
                <section className={cn('w-full flex-col bg-background lg:flex lg:w-72 lg:shrink-0 lg:border-r 2xl:w-88', alone ? 'hidden' : 'flex')}>
                    <header className="space-y-3 border-b p-5">
                        <div>
                            <h1 className="text-xl font-semibold">Inbox</h1>
                            <p className="text-sm text-muted-foreground">Files waiting to be filed. Only you and Inbox reviewers see what you send here.</p>
                        </div>
                        <UploadButton />
                        <p className="flex flex-wrap gap-x-5 text-sm">
                            {/* A page of its own, which also opens without a connection (W15.5). */}
                            <a href="/scan" className="text-primary underline underline-offset-4 lg:hidden">Scan with this phone</a>
                            <Link href="/scanning" className="text-primary underline underline-offset-4">How to scan paper</Link>
                        </p>
                        {upload_links && <p className="text-sm"><Link href="/upload-links" className="text-primary underline underline-offset-4">Upload links for people outside</Link></p>}
                        {emailsHeld > 0 && <p className="text-sm"><Link href="/scan-to-email" className="text-primary underline underline-offset-4">{emailsHeld === 1 ? '1 held email to decide' : `${formatCount(emailsHeld)} held emails to decide`}</Link></p>}
                        <p className="text-sm text-muted-foreground">{formatCount(ready)} to file{waiting > ready && `, ${formatCount(waiting - ready)} being checked`} · oldest first</p>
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
                                        <div className="flex items-start justify-between gap-2">
                                            <span className="min-w-0 text-sm font-medium wrap-anywhere">{item.filename}</span>
                                            <Badge variant={state.variant}>{state.label}</Badge>
                                        </div>
                                        <p className="text-xs text-muted-foreground">
                                            {cameFrom(item)} · {formatTime(item.created_at)} · {formatSize(item.size_bytes)}
                                            {item.status === 'quarantined' && (item.slow ? ' · takes longer than usual' : ' · usually under a minute')}
                                        </p>
                                        {item.signature && <p className={cn('text-xs', signatureSaid(item.signature).careful ? 'text-warn' : 'text-muted-foreground')}>{signatureSaid(item.signature).line}</p>}
                                        {item.virus && <p className="text-xs text-destructive">A virus was found in it since. Nobody can download it.</p>}
                                        {item.unchecked && <p className="text-xs text-warn">{uncheckedLine(item.unchecked)}</p>}
                                        {item.hard_to_read && <p className="text-xs text-warn">Hard to read, so search will miss words. Scan it again if you still have the paper.</p>}
                                        {item.same.length > 0 && <p className="text-xs text-muted-foreground">Already in Recordant</p>}
                                        {item.reject_reason && <p className={cn('text-xs', item.status === 'held' ? 'text-warn' : 'text-destructive')}>{item.reject_reason}</p>}
                                        {item.can_put_away && <PutAway item={item} />}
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
                    <TakenOut items={aside} />
                    </div>
                </section>
                <section className={cn('min-w-0 flex-1 flex-col bg-background lg:flex', alone ? 'flex' : 'hidden')}>
                    {current && splitting ? (
                        <SplitScan key={current.id} item={current} onClose={() => closeSplit(setSplit)} />
                    ) : current ? (
                        <>
                            <div className="flex items-center justify-between gap-3 border-b px-4 py-2 xl:hidden">
                                <Link href="/inbox" className="inline-flex min-h-9 items-center gap-1.5 text-sm text-primary underline underline-offset-4 lg:hidden"><ArrowLeft className="size-4" aria-hidden /> Inbox</Link>
                                <Button type="button" variant="outline" size="sm" aria-expanded={asked} className="ml-auto" onClick={() => setAsked(!asked)}>{asked ? 'Hide the file' : 'Show the file'}</Button>
                            </div>
                            {/* The file beside its form, or over it where there is no room (W3.7). */}
                            <div className="flex min-h-0 flex-1 flex-col xl:flex-row">
                                {shown && (
                                    <div className="max-h-[50vh] shrink-0 overflow-y-auto border-b p-4 xl:max-h-none xl:flex-1 xl:border-r xl:border-b-0">
                                        <VersionPreview key={current.id} pages={`/inbox/${current.document_id}/pages`} reload="items" canDownload={auth.can.download} file={{ ...current, name: current.filename, media_type: current.mime_type }} />
                                    </div>
                                )}
                                <div className="min-h-0 min-w-0 flex-1 xl:w-100 xl:flex-none 2xl:w-md">
                                    <FilingPanel key={current.id} item={current} reading={reading} types={document_types} linkTypes={link_types} folders={folders} suggested={suggested_folders} onSplit={() => setSplit(current.id)} />
                                </div>
                            </div>
                        </>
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

/** Takes one that was not accepted out of its sender's list, once they have seen why. */
function PutAway({ item }: { item: InboxItem }) {
    const [busy, setBusy] = useState(false);
    return (
        <Button type="button" variant="outline" size="xs" disabled={busy} aria-label={`Put away: ${item.filename}`} onClick={() => router.post(`/uploads/${item.id}/put-away`, {}, {
            preserveScroll: true,
            preserveState: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
        })}>Put away</Button>
    );
}

/** The keyboard goes back to the button that opened it. */
function closeSplit(setSplit: (to: null) => void): void {
    setSplit(null);
    requestAnimationFrame(() => document.getElementById('split-scan')?.focus());
}

const WIDE = '(min-width: 80rem)';

/** Whether there is room for the file beside its form: it is only fetched, and logged as opened, where it is seen. */
function useWide(): boolean {
    return useSyncExternalStore(
        (changed) => {
            const query = window.matchMedia(WIDE);
            query.addEventListener('change', changed);
            return () => query.removeEventListener('change', changed);
        },
        () => window.matchMedia(WIDE).matches,
    );
}
