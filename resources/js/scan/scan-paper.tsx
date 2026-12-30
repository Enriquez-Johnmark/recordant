// The Scan page (W15.5, D-252): photograph the pages of a paper, make one PDF
// of them and send it to the Inbox, or keep it on the phone until there is a
// connection. It is no page of Inertia's: it opens without a connection, so
// everything it needs is in it.
import { Camera, CircleCheck, CloudOff, FileUp, Images, LogIn, type LucideIcon, TriangleAlert, X } from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Progress } from '@/components/ui/progress';
import { formatSize } from '@/lib/format';
import { pdfOf } from '@/lib/scan-pdf';
import { sendScans, uploadOf } from '@/lib/scan-sending';
import { dropPage, dropScan, fileNameOf, keepPage, keepScan, pagesOf, type Scan, type ScanPage, scansOf, waitingElsewhere, type Whose } from '@/lib/scans';
import { cn } from '@/lib/utils';
import { currentUploads, onUploads, percentOf, retryUpload, stopUpload, type Upload } from '@/lib/uploads';
import { keepThisPage } from './keep';
import { pageOf } from './photo';
import { askWhose, type Standing } from './whose';

const HOME = '/scan';
const NOT_KEPT = 'This phone could not keep it. It may be full: delete something and try again.';

export function ScanPaper() {
    const [standing, setStanding] = useState<Standing>({ state: 'asking', whose: null });
    const [kept, setKept] = useState(false);

    useEffect(() => {
        let latest = 0;
        const ask = async () => {
            latest += 1;
            const turn = latest;
            const answer = await askWhose();
            if (turn === latest) setStanding(answer);
        };
        const seen = () => { if (document.visibilityState === 'visible') void ask(); };
        void ask();
        const keep = () => { keepThisPage().then(setKept, () => {}); };
        // Its fonts too, which come after the page itself.
        void document.fonts.ready.then(keep);
        for (const change of ['online', 'offline']) window.addEventListener(change, ask);
        document.addEventListener('visibilitychange', seen);
        return () => {
            for (const change of ['online', 'offline']) window.removeEventListener(change, ask);
            document.removeEventListener('visibilitychange', seen);
        };
    }, []);

    const { state, whose } = standing;
    return (
        <div className="min-h-dvh bg-background">
            <header className="bg-shell">
                <div className="mx-auto flex min-h-14 max-w-xl flex-wrap items-center justify-between gap-x-4 px-4 py-2">
                    <span className="text-[15px] font-semibold tracking-tight text-white">Recordant</span>
                    {whose && <span className="min-w-0 text-sm text-shell-foreground wrap-anywhere">{whose.company_name}</span>}
                </div>
            </header>
            <main className="mx-auto max-w-xl px-4 py-6">
                <h1 className="text-2xl font-semibold tracking-tight">Scan paper</h1>
                <p className="mt-1 text-sm text-muted-foreground">Photograph each page. They become one PDF in your Inbox.</p>
                <div aria-live="polite" className="empty:hidden"><Connection standing={standing} /></div>
                {whose && <Work key={`${whose.user}-${whose.company}`} whose={whose} connected={state === 'connected'} />}
                <div className="mt-8 grid gap-2 text-sm">
                    {state === 'connected' && <p><a href="/inbox" className="text-primary underline underline-offset-4">Open the Inbox</a></p>}
                    {kept && <p className="text-muted-foreground">This page also opens without a connection.</p>}
                </div>
            </main>
        </div>
    );
}

function Connection({ standing }: { standing: Standing }) {
    const { state, whose } = standing;
    if (state === 'asking' || state === 'connected') return null;
    if (state === 'refused') return <Notice icon={TriangleAlert}>{standing.why}</Notice>;
    if (state === 'signed-out') {
        return (
            <Notice icon={LogIn}>
                {whose ? 'Sign in to send your scans. They stay on this phone until then.' : 'Sign in first, so that your scans go to the right company.'}
                <Button asChild className="mt-3 flex h-11 w-full"><a href="/inbox">Sign in</a></Button>
            </Notice>
        );
    }
    return <Notice icon={CloudOff}>{whose ? 'No connection. Go on scanning: your scans are sent once you are connected and Recordant is open.' : 'No connection. Connect and sign in once, so that your scans go to the right company.'}</Notice>;
}

const Notice = ({ icon: Icon, children }: { icon: LucideIcon; children: ReactNode }) => (
    <div className="mt-4 rounded-lg border border-warn/25 bg-warn-soft px-4 py-3 text-sm text-warn">
        <div className="flex gap-2"><Icon className="mt-0.5 size-4 shrink-0" aria-hidden /><div className="flex-1">{children}</div></div>
    </div>
);

function Work({ whose, connected }: { whose: Whose; connected: boolean }) {
    const [pages, setPages] = useState<ScanPage[]>([]);
    const [scans, setScans] = useState<Scan[]>([]);
    const [others, setOthers] = useState<string[]>([]);
    const [name, setName] = useState('');
    const [busy, setBusy] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);

    const read = useCallback(async () => {
        const [made, waiting, elsewhere] = await Promise.all([pagesOf(whose), scansOf(whose), waitingElsewhere(whose)]);
        setPages(made);
        setScans(waiting);
        setOthers(elsewhere);
    }, [whose]);
    const send = useCallback(async () => {
        await read();
        if (connected) await sendScans(whose, HOME);
    }, [connected, read, whose]);
    useEffect(() => {
        const start = async () => {
            try {
                await send();
            } catch {
                setError('This browser keeps nothing on the phone. Open Recordant outside a private window.');
            }
        };
        void start();
    }, [send]);

    /** Do one thing at a time, and say what the phone could not do. */
    async function work(what: string, step: () => Promise<void>) {
        setBusy(what);
        setError(null);
        try {
            await step();
        } catch (failed) {
            setError(failed instanceof Unreadable ? failed.message : NOT_KEPT);
        } finally {
            await send().catch(() => {});
            setBusy(null);
        }
    }

    const add = (photos: File[]) => work(photos.length === 1 ? 'Adding the photo…' : `Adding ${photos.length} photos…`, async () => {
        for (const photo of photos) {
            const page = await pageOf(photo).catch(() => { throw new Unreadable(`${photo.name} is not a photo this phone can read.`); });
            await keepPage(whose, page);
            setPages(await pagesOf(whose));
        }
    });
    const finish = () => work('Making the PDF…', async () => {
        const at = new Date();
        const pdf = pdfOf(pages.map(({ jpeg, width, height }) => ({ jpeg: new Uint8Array(jpeg), width, height })));
        await keepScan(whose, { name: fileNameOf(name, at), type: 'application/pdf', bytes: pdf.buffer, pages: pages.length, at: at.getTime() }, pages);
        setName('');
        // Asked for only when it has to stay, and never waited for: Firefox
        // makes it a question, which may stand there unanswered.
        if (!connected) void navigator.storage?.persist?.().catch(() => false);
    });
    const take = (files: File[]) => work('Adding the file…', async () => {
        for (const file of files) await keepScan(whose, { name: file.name, type: file.type, bytes: await file.arrayBuffer(), pages: null, at: file.lastModified });
    });

    return (
        <>
            {error && <p role="alert" className="mt-4 rounded-lg border border-destructive/25 bg-danger-soft px-4 py-3 text-sm text-destructive">{error}</p>}
            {pages.length > 0 && (
                <ol aria-label="Pages of this scan" className="mt-6 grid grid-cols-3 gap-3 sm:grid-cols-4">
                    {pages.map((page, at) => (
                        <li key={page.id} className="relative">
                            <img src={page.small} alt={`Page ${at + 1}`} className="aspect-[3/4] w-full rounded-md border bg-card object-contain" />
                            <span className="absolute bottom-1.5 left-1.5 rounded bg-shell px-1.5 text-xs font-medium text-white tabular-nums" aria-hidden>{at + 1}</span>
                            <Button size="icon-lg" variant="outline" disabled={busy !== null} className="absolute top-0 right-0 size-11 rounded-full" aria-label={`Remove page ${at + 1}`} onClick={() => work('Removing the page…', () => dropPage(page.id))}><X aria-hidden /></Button>
                        </li>
                    ))}
                </ol>
            )}

            <div className="mt-6 grid gap-3">
                <Choose label={pages.length === 0 ? 'Photograph a page' : 'Photograph the next page'} icon={<Camera aria-hidden />} main={pages.length === 0} busy={busy !== null} accept="image/*" camera onChosen={add} />
                <div className={cn('grid gap-3', pages.length === 0 && 'min-[360px]:grid-cols-2')}>
                    <Choose label="Choose photos" icon={<Images aria-hidden />} busy={busy !== null} accept="image/*" multiple onChosen={add} />
                    {pages.length === 0 && <Choose label="Send a PDF or file" icon={<FileUp aria-hidden />} busy={busy !== null} multiple onChosen={take} />}
                </div>
            </div>
            <output aria-live="polite" className="mt-3 block text-sm text-muted-foreground empty:hidden">{busy}</output>

            {pages.length > 0 && (
                <form className="mt-6 grid gap-3 rounded-lg border bg-card p-4" onSubmit={(event) => { event.preventDefault(); void finish(); }}>
                    <div className="grid gap-1.5">
                        <Label htmlFor="name">Name (optional)</Label>
                        <Input id="name" className="h-11" value={name} maxLength={150} autoComplete="off" onChange={(event) => setName(event.target.value)} aria-describedby="name-hint" />
                        <p id="name-hint" className="text-xs text-muted-foreground">Such as “Lease, Unit 4B”. Without one it gets the date and time.</p>
                    </div>
                    <Button type="submit" className="h-12 text-base" disabled={busy !== null}>
                        {connected ? 'Send' : 'Keep and send later'} · {pages.length === 1 ? '1 page' : `${pages.length} pages`}
                    </Button>
                </form>
            )}

            <Waiting scans={scans} connected={connected} onDelete={(scan) => work('Deleting it…', async () => {
                const upload = uploadOf(scan);
                if (upload) stopUpload(upload);
                await dropScan(scan.id);
            })} />
            {others.length > 0 && <p className="mt-4 text-sm text-muted-foreground">You also have scans waiting for {new Intl.ListFormat('en').format(others)}. Work in that company to send them.</p>}
        </>
    );
}

class Unreadable extends Error {}

/**
 * Safari removes what a site keeps after 7 days without a visit, except from
 * one on the home screen. Only an iPhone or iPad says whether it is there.
 */
const mayForget = () => 'standalone' in navigator && navigator.standalone === false;

function Choose({ label, icon, main = false, busy, accept, camera = false, multiple = false, onChosen }: { label: string; icon: ReactNode; main?: boolean; busy: boolean; accept?: string; camera?: boolean; multiple?: boolean; onChosen: (files: File[]) => void }) {
    const input = useRef<HTMLInputElement>(null);
    return (
        <>
            <input ref={input} type="file" hidden {...(accept && { accept })} {...(camera && { capture: 'environment' as const })} multiple={multiple} onChange={(event) => {
                const files = [...(event.target.files ?? [])];
                event.target.value = '';
                if (files.length > 0) onChosen(files);
            }} data-testid={label} />
            <Button type="button" variant={main ? 'default' : 'outline'} disabled={busy} className={main || camera ? 'h-12 text-base' : 'h-11'} onClick={() => input.current?.click()}>{icon} {label}</Button>
        </>
    );
}

function Waiting({ scans, connected, onDelete }: { scans: Scan[]; connected: boolean; onDelete: (scan: Scan) => void }) {
    const uploads = useSyncExternalStore(onUploads, currentUploads);
    const sent = uploads.filter(({ home, state }) => home === HOME && state === 'sent');
    const waiting = scans.map((scan) => ({ scan, upload: uploads.find(({ key }) => key === uploadOf(scan)) ?? null })).filter(({ upload }) => upload?.state !== 'sent');
    return (
        <>
            {waiting.length > 0 && (
                <section className="mt-8">
                    <h2 className="font-semibold">Only on this phone</h2>
                    <p className="mt-1 text-sm text-muted-foreground">Keep the paper until these are sent.</p>
                    {mayForget() && <p className="mt-1 text-sm text-warn">This iPhone may delete them after 7 days. Put Recordant on the home screen and scan from there, and it keeps them.</p>}
                    <ul className="mt-3 divide-y rounded-lg border bg-card">{waiting.map(({ scan, upload }) => <WaitingScan key={scan.id} scan={scan} upload={upload} connected={connected} onDelete={() => onDelete(scan)} />)}</ul>
                </section>
            )}
            <div aria-live="polite" className="empty:hidden">
                {sent.length > 0 && (
                    <section className="mt-8">
                        <h2 className="font-semibold">Sent</h2>
                        <ul className="mt-3 divide-y rounded-lg border bg-card">
                            {sent.map(({ key, name }) => <li key={key} className="flex items-start gap-2 px-4 py-3 text-sm"><CircleCheck className="mt-0.5 size-4 shrink-0 text-ok" aria-hidden /><span className="min-w-0 wrap-anywhere">{name}</span></li>)}
                        </ul>
                        <p className="mt-2 text-sm text-muted-foreground">Each is in the Inbox after its security check.</p>
                    </section>
                )}
            </div>
        </>
    );
}

function WaitingScan({ scan, upload, connected, onDelete }: { scan: Scan; upload: Upload | null; connected: boolean; onDelete: () => void }) {
    const [asked, setAsked] = useState(false);
    const moving = upload?.state === 'sending';
    const standing = !connected || !upload || upload.state === 'waiting' ? 'Waiting for the connection' : { queued: 'Next in line', sending: `${percentOf(upload)}%`, failed: 'Not sent', sent: 'Sent' }[upload.state];
    return (
        <li className="grid gap-2 px-4 py-3 text-sm">
            <p className="font-medium wrap-anywhere">{scan.name}</p>
            <p className="text-muted-foreground tabular-nums">
                {scan.pages !== null && `${scan.pages === 1 ? '1 page' : `${scan.pages} pages`} · `}{formatSize(scan.bytes.byteLength)}<span aria-hidden={moving}> · {standing}</span>
            </p>
            {moving && upload && <Progress value={percentOf(upload)} aria-label={`Sending ${scan.name}`} />}
            {upload?.error && <p className="text-destructive">{upload.error}</p>}
            {asked && <p>Delete it from this phone? It was not sent.</p>}
            <p className="flex flex-wrap gap-2">
                {asked ? (
                    <>
                        <Button variant="destructive" className="h-11" onClick={onDelete}>Delete</Button>
                        <Button variant="outline" className="h-11" onClick={() => setAsked(false)}>Keep it</Button>
                    </>
                ) : (
                    <>
                        {upload?.state === 'failed' && upload.again && <Button variant="outline" className="h-11" aria-label={`Try again: ${scan.name}`} onClick={() => retryUpload(upload.key)}>Try again</Button>}
                        <Button variant="outline" className="h-11" aria-label={`Delete ${scan.name}`} onClick={() => setAsked(true)}>Delete</Button>
                    </>
                )}
            </p>
        </li>
    );
}
