// A Folder open to someone outside (W12.2, D-250): its Documents, each with
// its title, type and date alone.
import { Head, Link } from '@inertiajs/react';
import { ChevronRight } from 'lucide-react';
import { Button } from '@/components/ui/button';
import PortalLayout from '@/layouts/PortalLayout';
import { formatCount } from '@/lib/format';
import { documentLine, type Host, type OutsideDocument, type Shelf } from '@/lib/portal';

type Props = { host: Host; folder: Shelf; listing: { documents: OutsideDocument[]; page: number; pages: number; total: number } };

export default function Folder({ host, folder, listing }: Props) {
    const { documents, page, pages, total } = listing;
    const here = `/portal/${host.id}/folders/${folder.id}`;
    return (
        <PortalLayout host={host}>
            <Head title={folder.path} />
            <Link href={`/portal/${host.id}`} className="text-sm text-primary underline-offset-4 hover:underline">{host.name}</Link>
            <h1 className="mt-1 text-2xl font-semibold tracking-tight break-words">{folder.path}</h1>
            <p className="mt-1 text-sm text-muted-foreground tabular-nums">{total === 1 ? '1 document' : `${formatCount(total)} documents`}</p>
            {documents.length > 0 && (
                <ul aria-label="Documents" className="mt-6 divide-y rounded-lg border bg-card">
                    {documents.map((document) => (
                        <li key={document.id}>
                            <Link href={`/portal/${host.id}/documents/${document.id}`} className="flex min-h-12 items-center gap-3 px-5 py-3 text-sm outline-none hover:bg-muted/50 focus-visible:ring-[3px] focus-visible:ring-ring/50">
                                <span className="min-w-0 grow">
                                    <span className="block font-medium break-words">{document.title}</span>
                                    <span className="mt-0.5 block text-muted-foreground">{documentLine(document)}</span>
                                </span>
                                <ChevronRight className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
            {pages > 1 && (
                <nav aria-label="Pages" className="mt-4 flex items-center justify-between gap-3 text-sm">
                    {page > 1 ? <Button asChild variant="outline" size="sm"><Link href={`${here}?page=${page - 1}`}>Previous</Link></Button> : <span />}
                    <span className="tabular-nums">Page {formatCount(page)} of {formatCount(pages)}</span>
                    {page < pages ? <Button asChild variant="outline" size="sm"><Link href={`${here}?page=${page + 1}`}>Next</Link></Button> : <span />}
                </nav>
            )}
        </PortalLayout>
    );
}
