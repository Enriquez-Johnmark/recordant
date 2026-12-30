// What a Version's file looks like (W3.6, D-192): one page at a time, as a
// picture made by the server, or its text where it is one. The file itself is
// never opened in the browser.
import { ChevronLeft, ChevronRight, FileQuestion } from 'lucide-react';
import { type ReactNode, type RefObject, useEffect, useState } from 'react';
import { Button } from '@/components/ui/button';
import { useAsking } from '@/lib/asking';
import { formatCount } from '@/lib/format';
import { comes, never, previewNote, type ShownFile } from '@/lib/preview';

/** How often to ask for a preview on its way, and how many times. */
const EVERY = 3000;
const TIMES = 40;

type Props = {
    /** Where its pages are, without the number at the end. */
    pages: string;
    /** The page's prop that says how far they are. */
    reload: string;
    /** Whether they can save the file, to say so where it isn't shown. */
    canDownload: boolean;
    /** What the Version is called, such as "v2 · Rev B"; none where it is the only file. */
    name?: string;
    file: ShownFile;
    heading?: RefObject<HTMLHeadingElement | null>;
    /** The page it opens at. */
    start?: number;
};

/** Give it the Version's number or the item's id as its `key`: another file starts at its first page, or at `start`. */
export function VersionPreview({ pages, reload, canDownload, name, file, heading, start = 1 }: Props) {
    const [turned, setPage] = useState(start);
    const waited = useComing(comes(file), reload);
    const note = previewNote(file, waited, canDownload);
    const { preview } = file;
    const ready = never(file) ? 0 : (preview?.ready ?? 0);
    const page = Math.max(1, Math.min(turned, ready));

    return (
        <section aria-labelledby="preview-title" className="min-w-0 rounded-lg border bg-card">
            <div className="flex min-h-15 flex-wrap items-center justify-between gap-x-4 gap-y-2 px-5 py-3">
                <h2 id="preview-title" ref={heading} tabIndex={-1} className="min-w-0 scroll-mt-4 text-base font-semibold break-words outline-none">
                    Preview{name && <span className="font-normal text-muted-foreground"> of {name}</span>}
                </h2>
                {ready > 1 && (
                    <div className="flex items-center gap-2">
                        <Button variant="outline" size="icon-sm" aria-label="Previous page" disabled={page === 1} onClick={() => setPage(page - 1)}><ChevronLeft aria-hidden /></Button>
                        <p aria-live="polite" className="text-sm tabular-nums">Page {formatCount(page)} of {formatCount(ready)}</p>
                        <Button variant="outline" size="icon-sm" aria-label="Next page" disabled={page === ready} onClick={() => setPage(page + 1)}><ChevronRight aria-hidden /></Button>
                    </div>
                )}
            </div>
            {ready > 0 && (preview?.text
                ? <TextPage url={`${pages}/1`} file={file} />
                : <PicturePage url={`${pages}/${page}`} page={page} file={file} />)}
            {note && (
                <output className="flex items-start gap-2 border-t px-5 py-4 text-sm text-muted-foreground">
                    {ready === 0 && !comes(file) && <FileQuestion className="mt-0.5 size-4 shrink-0" aria-hidden />}
                    {note}
                </output>
            )}
        </section>
    );
}

/** Ask the server again while something is to come. True once it took too long. */
function useComing(coming: boolean, reload: string): boolean {
    const { start, stop } = useAsking(EVERY, [reload]);
    const [waited, setWaited] = useState(false);
    useEffect(() => {
        if (!coming || waited) return;
        start();
        const enough = setTimeout(() => setWaited(true), EVERY * TIMES);
        return () => {
            stop();
            clearTimeout(enough);
        };
    }, [coming, waited, start, stop]);
    return waited;
}

function PicturePage({ url, page, file }: { url: string; page: number; file: ShownFile }) {
    // Which address is loaded or failed, so that a page turned to starts anew.
    const [loaded, setLoaded] = useState<string | null>(null);
    const [failed, setFailed] = useState<string | null>(null);
    const [attempt, setAttempt] = useState(0);
    // The page before it says how high the next will be: nothing jumps.
    const [height, setHeight] = useState(320);
    const source = attempt > 0 ? `${url}?again=${attempt}` : url;

    return (
        <Frame height={loaded === source ? undefined : height}>
            {failed === source ? <NotNow onAgain={() => setAttempt(attempt + 1)} /> : (
                <>
                    {loaded !== source && <p className="absolute inset-x-0 top-0 p-5 text-sm text-muted-foreground">Loading page {formatCount(page)}…</p>}
                    <a href={url} target="_blank" rel="noreferrer" aria-label={`Open page ${page} on its own, in a new tab`} className="block rounded-xs focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">
                        <img
                            key={source}
                            src={source}
                            alt={`Page ${page} of ${file.name}`}
                            onLoad={(event) => { setLoaded(source); setHeight(event.currentTarget.offsetHeight); }}
                            onError={() => setFailed(source)}
                            className={`mx-auto h-auto max-w-full border bg-white ${loaded === source ? 'block' : 'invisible absolute'}`}
                        />
                    </a>
                </>
            )}
        </Frame>
    );
}

function TextPage({ url, file }: { url: string; file: ShownFile }) {
    const [text, setText] = useState<string | null>(null);
    const [failed, setFailed] = useState(false);
    const [attempt, setAttempt] = useState(0);
    const source = attempt > 0 ? `${url}?again=${attempt}` : url;
    const again = () => {
        setFailed(false);
        setAttempt(attempt + 1);
    };

    useEffect(() => {
        const gone = new AbortController();
        const load = async () => {
            try {
                const answer = await fetch(source, { signal: gone.signal });
                if (!answer.ok) throw new Error(String(answer.status));
                setText(await answer.text());
            } catch {
                if (!gone.signal.aborted) setFailed(true);
            }
        };
        void load();
        return () => gone.abort();
    }, [source]);

    let shown = <p className="text-sm text-muted-foreground">Loading…</p>;
    if (failed) shown = <NotNow onAgain={again} />;
    else if (text === '') shown = <p className="text-sm text-muted-foreground">This file is empty.</p>;
    else if (text !== null) {
        // A field that takes no typing: a keyboard reaches and scrolls it.
        shown = (
            <textarea
                readOnly
                aria-label={`The text of ${file.name}`}
                value={text}
                wrap={file.media_type === 'text/csv' ? 'off' : 'soft'}
                rows={Math.min(text.split('\n').length + 1, 24)}
                className="block w-full resize-y rounded-xs border bg-white p-4 text-sm focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
            />
        );
    }
    return <Frame>{shown}</Frame>;
}

function Frame({ height, children }: { height?: number | undefined; children: ReactNode }) {
    return <div className="relative border-t bg-muted p-3 sm:p-5" style={height ? { minHeight: height } : undefined}>{children}</div>;
}

function NotNow({ onAgain }: { onAgain: () => void }) {
    return (
        <div role="alert" className="flex flex-wrap items-center gap-3 text-sm">
            <p>This page can’t be shown right now.</p>
            <Button variant="outline" size="sm" onClick={onAgain}>Try again</Button>
        </div>
    );
}
