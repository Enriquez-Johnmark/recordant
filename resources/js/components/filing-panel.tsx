import { useForm } from '@inertiajs/react';
import { CheckCircle2, Fingerprint } from 'lucide-react';
import type { FormEvent } from 'react';
import { FieldError } from '@/components/field-error';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Separator } from '@/components/ui/separator';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { formatSize } from '@/lib/format';
import type { DocumentType, FolderChoice, InboxItem } from '@/types';

function Step({ n, title, children }: { n: number; title: string; children: React.ReactNode }) {
    return (
        <section className="space-y-3">
            <h3 className="flex items-center gap-2 text-sm font-semibold">
                <span className="flex size-5 items-center justify-center rounded-full bg-primary text-[11px] text-primary-foreground">{n}</span>
                {title}
            </h3>
            {children}
        </section>
    );
}

// Rendered with key={item.id}, so each item starts with a fresh form.
export function FilingPanel({ item, types, folders }: { item: InboxItem; types: DocumentType[]; folders: FolderChoice[] }) {
    const titleFromName = item.filename.replace(/\.[^.]+$/, '').replace(/[_-]+/g, ' ');
    const form = useForm({
        doc_type: '',
        file_as: 'official' as 'official' | 'draft',
        title: titleFromName,
        reference: '',
        document_date: '',
        folder: '',
        paper_location: '',
    });

    function chooseType(name: string) {
        const type = types.find((t) => t.name === name);
        form.setData((data) => ({ ...data, doc_type: name, file_as: type?.file_as ?? data.file_as }));
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/inbox/${item.document_id}/file`, { preserveScroll: true });
    }

    return (
        <form onSubmit={submit} className="flex h-full flex-col" aria-label={`File ${item.filename}`}>
            <div className="space-y-1 border-b p-5">
                <h2 className="truncate font-semibold" title={item.filename}>{item.filename}</h2>
                <p className="text-xs text-muted-foreground">{formatSize(item.size_bytes)} · {item.mime_type}</p>
                <div className="flex flex-wrap gap-1.5 pt-1">
                    <Badge variant="secondary"><CheckCircle2 /> Checked</Badge>
                    <Badge variant="secondary" title={item.sha256 ?? ''}><Fingerprint /> Fingerprint recorded</Badge>
                </div>
            </div>

            <div className="flex-1 space-y-6 overflow-y-auto p-5">
                <Step n={1} title="What is it?">
                    <div className="space-y-2">
                        <Label htmlFor="doc_type">Document type</Label>
                        <Select value={form.data.doc_type} onValueChange={chooseType}>
                            <SelectTrigger id="doc_type" className="w-full"><SelectValue placeholder="Choose a type" /></SelectTrigger>
                            <SelectContent>
                                {types.map((t) => <SelectItem key={t.name} value={t.name}>{t.name}</SelectItem>)}
                            </SelectContent>
                        </Select>
                        <FieldError message={form.errors.doc_type} />
                    </div>
                    <div className="space-y-2">
                        <Label>File as</Label>
                        <ToggleGroup type="single" variant="outline" value={form.data.file_as}
                            onValueChange={(v) => v && form.setData('file_as', v as 'official' | 'draft')}>
                            <ToggleGroupItem value="official" className="px-4">Official record</ToggleGroupItem>
                            <ToggleGroupItem value="draft" className="px-4">Draft</ToggleGroupItem>
                        </ToggleGroup>
                    </div>
                </Step>
                <Separator />
                <Step n={2} title="Details">
                    <div className="space-y-2">
                        <Label htmlFor="title">Title</Label>
                        <Input id="title" value={form.data.title} onChange={(e) => form.setData('title', e.target.value)} />
                        <FieldError message={form.errors.title} />
                    </div>
                    <div className="grid grid-cols-2 gap-3">
                        <div className="space-y-2">
                            <Label htmlFor="reference">Reference no.</Label>
                            <Input id="reference" value={form.data.reference} onChange={(e) => form.setData('reference', e.target.value)} />
                        </div>
                        <div className="space-y-2">
                            <Label htmlFor="document_date">Document date</Label>
                            <Input id="document_date" type="date" value={form.data.document_date} onChange={(e) => form.setData('document_date', e.target.value)} />
                            <FieldError message={form.errors.document_date} />
                        </div>
                    </div>
                </Step>
                <Separator />
                <Step n={3} title="Where it goes">
                    <div className="space-y-2">
                        <Label htmlFor="folder">Folder</Label>
                        {folders.length > 0 ? (
                            <Select value={form.data.folder} onValueChange={(v) => form.setData('folder', v)}>
                                <SelectTrigger id="folder" className="w-full"><SelectValue placeholder="Choose a Folder" /></SelectTrigger>
                                <SelectContent>
                                    {folders.map((f) => <SelectItem key={f.id} value={f.id}>{f.path}</SelectItem>)}
                                </SelectContent>
                            </Select>
                        ) : (
                            <p id="folder" className="text-xs text-muted-foreground">
                                There is no Folder you can file into yet. Ask someone who manages a Folder to let you contribute to it.
                            </p>
                        )}
                        <FieldError message={form.errors.folder} />
                    </div>
                </Step>
                <Separator />
                <Step n={4} title="Paper original">
                    <div className="space-y-2">
                        <Label htmlFor="paper_location">Where the paper original is kept (if any)</Label>
                        <Input id="paper_location" placeholder="e.g. Cabinet B, drawer 2" value={form.data.paper_location} onChange={(e) => form.setData('paper_location', e.target.value)} />
                    </div>
                </Step>
            </div>

            <div className="flex justify-end gap-2 border-t p-4">
                <Button type="submit" disabled={form.processing}>File document</Button>
            </div>
        </form>
    );
}
