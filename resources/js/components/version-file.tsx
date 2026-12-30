// The file of a Version on the Document page (W3.6, D-192): what it is called,
// how large it is, and the button that saves it. The button is there only for
// someone whose role downloads; the server checks each time, whoever asks. Under
// it, when it was last compared with what was stored (W5.3, D-196).
import { Link, usePage } from '@inertiajs/react';
import { Download, FileSearch, ScanText, ShieldQuestion, TriangleAlert } from 'lucide-react';
import type { ReactNode } from 'react';
import { SearchableCopy } from '@/components/searchable-copy';
import { UnlockedCopy } from '@/components/unlocked-copy';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { hardToRead, type OriginalFile, partlySearchable } from '@/lib/document-page';
import { formatDate, formatSize } from '@/lib/format';
import { uncheckedLine, uncheckedMeaning } from '@/lib/unchecked';
import { virusInside } from '@/lib/unlocking';
import type { SharedProps } from '@/types';

/** `changes`: whether the person may change the Document. */
export function VersionFile({ document, number, file, changes = false, children }: { document: string; number: number; file: OriginalFile; changes?: boolean; children?: ReactNode }) {
    const { auth } = usePage<SharedProps>().props;
    const hard = hardToRead(file);
    const virus = file.virus;
    return (
        <div className="mt-3">
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
                <p className="min-w-0 text-sm break-words">
                    {file.name} <span className="whitespace-nowrap text-muted-foreground tabular-nums">{formatSize(file.size)}</span>
                </p>
                {auth.can.download && file.checked?.sound !== false && !virus && (
                    <Button asChild variant="outline" size="sm">
                        {/* The browser saves what comes and stays on the page. */}
                        <a href={`/documents/${document}/versions/${number}/download`} aria-label={`Download, v${number}`}><Download aria-hidden /> Download</a>
                    </Button>
                )}
                {auth.can.download && file.copy && <SearchableCopy document={document} number={number} copy={file.copy} />}
                {auth.can.download && file.unlock && !(virus && file.unlock.state === 'ready') && <UnlockedCopy document={document} number={number} unlock={file.unlock} changes={changes} />}
                {children}
            </div>
            {file.checked && (file.checked.sound ? (
                <p className="mt-1 text-xs text-muted-foreground">Integrity last verified {formatDate(file.checked.at)}</p>
            ) : (
                <p className="mt-2 flex max-w-prose items-start gap-2 text-sm text-destructive">
                    <TriangleAlert className="mt-0.5 size-4 shrink-0" aria-hidden />
                    This file is no longer exactly what was stored, so it can’t be downloaded. We are looking into it. Last checked {formatDate(file.checked.at)}.
                </p>
            ))}
            {virus && (
                <p className="mt-2 flex max-w-prose items-start gap-2 text-sm text-destructive">
                    <TriangleAlert className="mt-0.5 size-4 shrink-0" aria-hidden />{virusInside(virus, file.unlock)}
                </p>
            )}
            {file.unchecked && (
                <p className="mt-2 text-xs text-muted-foreground"><Badge variant="secondary" className="mr-2 text-warn"><ShieldQuestion aria-hidden /> {uncheckedLine(file.unchecked)}</Badge>{uncheckedMeaning(file.unchecked, Boolean(virus) || file.unlock?.state === 'ready')}</p>
            )}
            {file.first_pages !== null && (
                <p className="mt-2 text-xs text-muted-foreground"><Badge variant="secondary" className="mr-2"><FileSearch aria-hidden /> Partly searchable</Badge>{partlySearchable(file.first_pages)}</p>
            )}
            {hard && (
                <p className="mt-2 max-w-prose text-xs text-muted-foreground">
                    <Badge variant="secondary" className="mr-2 text-warn"><ScanText aria-hidden /> Hard to read</Badge>{hard} A sharper scan, added as a new Version, is read again. <Link href="/scanning" className="text-primary underline underline-offset-4">How to scan paper</Link>
                </p>
            )}
            {auth.can.download && file.media_type === 'text/csv' && (
                <p className="mt-2 text-xs text-muted-foreground">A CSV file can hold formulas that run when a spreadsheet opens it. Open it only if you trust who sent it.</p>
            )}
        </div>
    );
}
