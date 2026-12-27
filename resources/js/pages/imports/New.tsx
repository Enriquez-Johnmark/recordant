// Importing a folder or ZIP files (W15.4, D-220), for company admins: choose
// where they go and what to import, see what will happen and everything that
// is wrong, then send it all.
import { Head, Link, router } from '@inertiajs/react';
import { ArrowLeft, CircleCheck, Download, TriangleAlert } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Field } from '@/components/form-field';
import { FieldError } from '@/components/field-error';
import { ImportSource, selectionLine } from '@/components/import-source';
import { TypePicker } from '@/components/type-picker';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import CompanyLayout from '@/layouts/CompanyLayout';
import type { SeenFolder } from '@/lib/folders';
import { formatCount, formatSize } from '@/lib/format';
import { type Asked, checkImport, detailsOf, detailsTemplate, filesOf, type Preview, type Selection, sendImport, startImport } from '@/lib/imports';
import { save } from '@/lib/save';
import type { DocumentType } from '@/types';

/** How many lines a list on this page draws; the rest are counted. */
const SHOWN = 50;

type Props = {
    into: string | null;
    folders: SeenFolder[];
    document_types: DocumentType[];
    columns: string[];
    most_files: number;
    largest_said: string;
};

export default function New({ into, folders, document_types: types, columns, most_files: most, largest_said: largest }: Props) {
    const result = useRef<HTMLHeadingElement>(null);
    const csv = useRef<HTMLInputElement>(null);
    const [folder, setFolder] = useState(into ?? '');
    const [type, setType] = useState('');
    const [selection, setSelection] = useState<Selection | null>(null);
    const [details, setDetails] = useState<{ name: string; text: string } | null>(null);
    const [dayFirst, setDayFirst] = useState(false);
    const [refused, setRefused] = useState<string | null>(null);
    const [busy, setBusy] = useState<'checking' | 'starting' | null>(null);
    const [checked, setChecked] = useState<Preview | null>(null);

    useEffect(() => {
        if (checked) result.current?.focus();
    }, [checked]);

    /** Whatever is changed is checked again. */
    function changed<T>(set: (value: T) => void): (value: T) => void {
        return (value) => {
            set(value);
            setChecked(null);
            setRefused(null);
        };
    }

    const asked = (): Asked => ({
        folder,
        document_type: type,
        files: (selection?.files ?? []).map(({ path, size }) => ({ path, size })),
        details: details?.text ?? null,
        day_first: dayFirst,
    });

    async function attempt(what: 'checking' | 'starting', how: () => Promise<void>) {
        setBusy(what);
        setRefused(null);
        try {
            await how();
        } catch (error) {
            setRefused(error instanceof Error ? error.message : 'Something went wrong. Try again.');
        }
        setBusy(null);
    }
    const check = () => attempt('checking', async () => setChecked(await checkImport(asked())));
    const start = () => attempt('starting', async () => {
        const { id, files } = await startImport(asked());
        sendImport(id, files, selection?.files ?? []);
        router.visit(`/imports/${id}`);
    });
    const readDetails = (file: File | undefined) => {
        if (!file) return;
        void attempt('checking', async () => changed(setDetails)({ name: file.name, text: await detailsOf(file) }));
        if (csv.current) csv.current.value = '';
    };

    const waits = !selection || folder === '' || type === '';
    return (
        <CompanyLayout>
            <Head title="Import files" />
            <Link href="/imports" className="inline-flex items-center gap-x-1 rounded-sm text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
                <ArrowLeft className="size-3.5 shrink-0" aria-hidden /><span className="sr-only">Back to </span>Imports
            </Link>
            <h1 className="mt-2 text-2xl font-semibold tracking-tight">Import files</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">Bring in a whole folder at once. You see what will happen first, and get a report of every file.</p>

            <Part title="What to import">
                <ul className="mb-4 max-w-prose list-disc space-y-1 pl-5 text-sm">
                    <li>Up to {formatCount(most)} files at a time, each up to {largest}.</li>
                    <li>The folders inside become Folders in the one you choose. Those already there are used.</li>
                    <li>From Google Drive, OneDrive or Dropbox: use its folder on your computer, or download the folder there as a ZIP file.</li>
                </ul>
                <ImportSource most={most} chosen={selection !== null} busy={busy !== null} onChoose={changed(setSelection)} />
                {selection && <output className="mt-3 block text-sm [overflow-wrap:anywhere]">{selectionLine(selection)}</output>}
            </Part>

            <Part title="Where it goes">
                <div className="grid max-w-xl gap-5">
                    <Field id="folder" label="Folder" hint={folders.length === 0 ? 'You manage no Folder yet. Create one on the Folders page.' : undefined} error={undefined}>
                        <Select value={folder} onValueChange={changed(setFolder)} disabled={folders.length === 0}>
                            <SelectTrigger id="folder" className="w-full"><SelectValue placeholder="Choose a Folder" /></SelectTrigger>
                            <SelectContent>{folders.map((one) => <SelectItem key={one.id} value={one.id}>{one.path}</SelectItem>)}</SelectContent>
                        </Select>
                    </Field>
                    <div className="grid gap-1.5">
                        <Label htmlFor="type">Document type</Label>
                        <TypePicker id="type" types={types} value={type} onChange={changed(setType)} />
                        <p className="text-xs text-muted-foreground">For every file your list gives no other type.</p>
                    </div>
                </div>
            </Part>

            <Part title="Details of each file, if you have them">
                <div className="grid max-w-prose gap-2 text-sm">
                    <p>A CSV file can give each file a title, a type and other details. Choose the files above, download their list, fill it in with Excel, and add it here.</p>
                    <p className="text-muted-foreground">{columns.join(', ')}, and the fields of your Document types by their names.</p>
                </div>
                <div className="mt-4 flex flex-wrap gap-2">
                    <input ref={csv} type="file" accept=".csv,text/csv" hidden aria-label="The CSV file" data-testid="import-details" onChange={(e) => readDetails(e.target.files?.[0])} />
                    <Button variant="outline" disabled={!selection} onClick={() => selection && save(detailsTemplate(selection.files, columns), 'files-to-import.csv')}><Download aria-hidden /> Download the list of files</Button>
                    <Button variant="outline" disabled={busy !== null} onClick={() => csv.current?.click()}>{details ? 'Choose another CSV file' : 'Add a CSV file'}</Button>
                </div>
                {details && (
                    <div className="mt-4 grid gap-3 text-sm">
                        <p className="flex flex-wrap items-center gap-x-3 [overflow-wrap:anywhere]">{details.name} <Button variant="link" size="sm" className="h-auto p-0" onClick={() => changed(setDetails)(null)}>Leave it out</Button></p>
                        <label htmlFor="day-first" className="flex items-start gap-2">
                            <input id="day-first" type="checkbox" checked={dayFirst} onChange={(e) => changed(setDayFirst)(e.target.checked)} className="mt-0.5 size-4 shrink-0 accent-primary" />
                            <span>Dates such as 3/4/2026 start with the day <span className="text-muted-foreground">· Otherwise that is March 4.</span></span>
                        </label>
                    </div>
                )}
            </Part>

            <div className="mt-6 grid justify-items-start gap-3">
                {!checked && <Button disabled={waits || busy !== null} aria-describedby={waits ? 'check-waits' : undefined} onClick={() => void check()}>{busy === 'checking' ? 'Checking…' : 'Check what will happen'}</Button>}
                {!checked && waits && <p id="check-waits" className="text-xs text-muted-foreground">Choose first what to import, the Folder and the Document type.</p>}
                <FieldError message={refused ?? undefined} />
            </div>

            {checked && (
                <section aria-labelledby="result-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
                    <h2 ref={result} id="result-title" tabIndex={-1} className="text-base font-semibold outline-none">What will happen</h2>
                    {checked.problems.length > 0 ? <Problems preview={checked} /> : <Ready preview={checked} withDetails={details !== null} starting={busy === 'starting'} onStart={() => void start()} />}
                    {checked.problems.length > 0 && <Button className="mt-5" variant="outline" disabled={busy !== null} onClick={() => void check()}>Check again</Button>}
                </section>
            )}
        </CompanyLayout>
    );
}

function Part({ title, children }: { title: string; children: ReactNode }) {
    return (
        <section aria-label={title} className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
            <h2 className="mb-3 text-base font-semibold">{title}</h2>
            {children}
        </section>
    );
}

function More({ total }: { total: number }) {
    return total > SHOWN && <li className="py-2 text-muted-foreground">And {formatCount(total - SHOWN)} more.</li>;
}

function Problems({ preview }: { preview: Preview }) {
    return (
        <>
            <p className="mt-3 flex max-w-prose items-start gap-2 rounded-md border border-warn/25 bg-warn-soft px-4 py-3 text-sm text-warn">
                <TriangleAlert className="mt-0.5 size-4 shrink-0" aria-hidden /> {preview.all_problems === 1 ? 'One thing has' : `${formatCount(preview.all_problems)} things have`} to be put right first. Nothing was sent.
            </p>
            <ul className="mt-4 divide-y border-y text-sm">
                {preview.problems.slice(0, SHOWN).map(({ row, place, message }, index) => (
                    <li key={`${index} ${place}`} className="py-2.5">
                        <p className="font-medium [overflow-wrap:anywhere]">{row === null ? place : `Row ${row}, ${place}`}</p>
                        <p className="max-w-prose text-muted-foreground [overflow-wrap:anywhere]">{message}</p>
                    </li>
                ))}
                <More total={preview.all_problems} />
            </ul>
        </>
    );
}

function Ready({ preview, withDetails, starting, onStart }: { preview: Preview; withDetails: boolean; starting: boolean; onStart: () => void }) {
    const { files, bytes, folders, new_folders: made, left_out: left, all_left_out: allLeft, without_details: without } = preview;
    return (
        <>
            <ul className="mt-3 grid max-w-prose gap-2 text-sm">
                <Line>{filesOf(files)} will be sent, {formatSize(bytes)} together. Each is checked for viruses and then filed.</Line>
                <Line>{made === 0 ? 'No Folder has to be made.' : made === 1 ? '1 Folder will be made.' : `${formatCount(made)} Folders will be made.`}</Line>
                {withDetails && without > 0 && <Line>{filesOf(without)} {without === 1 ? 'is' : 'are'} not in your CSV file and {without === 1 ? 'gets' : 'get'} only the Document type.</Line>}
            </ul>
            {made > 0 && (
                <details className="mt-3 text-sm">
                    <summary className="cursor-pointer text-primary underline-offset-4 hover:underline">Folders to be made</summary>
                    <ul className="mt-2 divide-y border-y">{folders.slice(0, SHOWN).map((path) => <li key={path} className="py-2 [overflow-wrap:anywhere]">{path}</li>)}<More total={made} /></ul>
                </details>
            )}
            {allLeft > 0 && (
                <div className="mt-4 text-sm">
                    <h3 className="font-semibold">{filesOf(allLeft)} can’t be imported</h3>
                    <ul className="mt-2 divide-y border-y">
                        {left.slice(0, SHOWN).map(([path, why]) => <li key={path} className="py-2 [overflow-wrap:anywhere]">{path} <span className="text-muted-foreground">· {why === 'empty' ? 'It is empty.' : 'It is too large.'}</span></li>)}
                        <More total={allLeft} />
                    </ul>
                </div>
            )}
            <p className="mt-4 max-w-prose text-sm text-muted-foreground">Keep this tab open until everything is sent. You can go on working in it. If it is closed, choose the same folder again and it carries on.</p>
            <Button className="mt-4" disabled={starting || files === 0} onClick={onStart}>{starting ? 'Starting…' : files === 0 ? 'Nothing to import' : `Import ${filesOf(files)}`}</Button>
        </>
    );
}

function Line({ children }: { children: ReactNode }) {
    return <li className="flex items-start gap-2"><CircleCheck className="mt-0.5 size-4 shrink-0 text-ok" aria-hidden /><span>{children}</span></li>;
}
