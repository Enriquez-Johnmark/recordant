// A Document open to someone outside (W12.2, D-250): its Official Version, and
// nothing that says there is another.
import { Head, Link } from '@inertiajs/react';
import { Download } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { VersionPreview } from '@/components/version-preview';
import PortalLayout from '@/layouts/PortalLayout';
import { formatSize } from '@/lib/format';
import { documentLine, type Host, type OutsideShown } from '@/lib/portal';
import { uncheckedLine } from '@/lib/unchecked';

export default function Document({ host, document }: { host: Host; document: OutsideShown }) {
    const { title, folder, number, filename, size, media_type, unchecked, downloads, preview } = document;
    const versions = `/portal/${host.id}/documents/${document.id}/versions/${number}`;
    const file = { name: filename, media_type, preview, checked: null, unchecked, unlock: null };
    return (
        <PortalLayout host={host}>
            <Head title={title} />
            <Link href={`/portal/${host.id}/folders/${folder.id}`} className="text-sm break-words text-primary underline-offset-4 hover:underline">{folder.path}</Link>
            <div className="mt-1 flex flex-wrap items-start justify-between gap-x-6 gap-y-4">
                <div className="min-w-0">
                    <h1 className="text-2xl font-semibold tracking-tight break-words">{title}</h1>
                    <p className="mt-1 text-sm text-muted-foreground">{documentLine(document)}</p>
                    <p className="mt-1 text-sm break-words">{filename} <span className="whitespace-nowrap text-muted-foreground tabular-nums">{formatSize(size)}</span></p>
                    {unchecked && <p className="mt-1 text-sm text-warn">{uncheckedLine(unchecked)}</p>}
                </div>
                {downloads && (
                    <Button asChild>
                        {/* The browser saves what comes and stays on the page. */}
                        <a href={`${versions}/file`}><Download aria-hidden /> Download</a>
                    </Button>
                )}
            </div>
            {downloads && media_type === 'text/csv' && (
                <p className="mt-2 text-xs text-muted-foreground">A CSV file can hold formulas that run when a spreadsheet opens it. Open it only if you trust who sent it.</p>
            )}
            <div className="mt-6"><VersionPreview key={number} pages={`${versions}/pages`} reload="document" canDownload={downloads} file={file} /></div>
            <p className="mt-6 max-w-prose text-xs text-muted-foreground">{host.name} can see when you open this{downloads && ' or download it'}.</p>
        </PortalLayout>
    );
}
