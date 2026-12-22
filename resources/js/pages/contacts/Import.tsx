// Importing Contacts from a CSV file (W6.1, D-163), for company admins:
// choose the file, see what is in it and everything that is wrong, then
// import all of it or none. Nothing is stored until then, and a Contact that
// is already there is never changed.
import { Head, Link, useForm } from '@inertiajs/react';
import { ArrowLeft, CircleCheck, Download } from 'lucide-react';
import { cn } from 'cn';
import { Fragment, type ReactNode, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import CompanyLayout from '@/layouts/CompanyLayout';
import { type AlreadyThere, checkFile, type Preview, problemLine, templateUrl, toImport, whyThere } from '@/lib/contact-import';
import { countOf, kindLabel, rolesOf } from '@/lib/contacts';
import { formatCount, formatTin } from '@/lib/format';

/** How many rows a table on this page draws; the rest are counted. */
const SHOWN = 50;

export default function Import({ columns }: { columns: string[] }) {
    const input = useRef<HTMLInputElement>(null);
    const result = useRef<HTMLHeadingElement>(null);
    const [checking, setChecking] = useState(false);
    const [refused, setRefused] = useState<string | null>(null);
    const [checked, setChecked] = useState<{ file: File; preview: Preview } | null>(null);

    // Once it is drawn, which on a slow computer is later than the next frame.
    useEffect(() => {
        if (checked) result.current?.focus();
    }, [checked]);

    async function check(file: File | undefined) {
        if (!file) return;
        setChecking(true);
        setRefused(null);
        setChecked(null);
        try {
            setChecked({ file, preview: await checkFile(file) });
        } catch (error) {
            setRefused(error instanceof Error ? error.message : 'The file could not be checked.');
        }
        setChecking(false);
        // The same file can be chosen again once it is put right.
        if (input.current) input.current.value = '';
    }

    return (
        <CompanyLayout>
            <Head title="Import Contacts" />
            <Link href="/contacts" className="inline-flex items-center gap-x-1 rounded-sm text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
                <ArrowLeft className="size-3.5 shrink-0" aria-hidden /><span className="sr-only">Back to </span>Contacts
            </Link>
            <h1 className="mt-2 text-2xl font-semibold tracking-tight">Import Contacts</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">You see what is in the file first. Then every Contact in it is added, or none.</p>

            <section aria-labelledby="file-title" className="mt-8 rounded-lg border bg-card p-5 sm:p-6">
                <h2 id="file-title" className="text-base font-semibold">The file</h2>
                <div className="mt-2 grid max-w-prose gap-2 text-sm">
                    <p>A CSV file of up to 5,000 Contacts and 2 MB, with these headings in row 1. Only Name and Kind are needed.</p>
                    <p className="text-muted-foreground">{columns.join(', ')}</p>
                    <ul className="list-disc space-y-1 pl-5">
                        <li>Kind is Organisation, Person or Government agency.</li>
                        <li>Client and Supplier are Yes, No or empty.</li>
                        <li>Format the TIN column as text, so Excel keeps a zero at the start.</li>
                    </ul>
                </div>
                <div className="mt-5 flex flex-wrap gap-2">
                    <input ref={input} type="file" accept=".csv,text/csv" hidden aria-label="The CSV file" data-testid="contacts-csv" onChange={(e) => void check(e.target.files?.[0])} />
                    <Button variant={checked ? 'outline' : 'default'} disabled={checking} onClick={() => input.current?.click()}>
                        {checking ? 'Checking…' : checked ? 'Choose another file' : 'Choose a CSV file'}
                    </Button>
                    <Button variant="outline" asChild>
                        <a href={templateUrl(columns)} download="contacts-template.csv"><Download aria-hidden /> Download the template</a>
                    </Button>
                </div>
                {refused && <div className="mt-3"><FieldError message={refused} /></div>}
            </section>

            {checked && (
                <section aria-labelledby="result-title" className="mt-6 rounded-lg border bg-card">
                    <div className="p-5 sm:p-6">
                        <h2 ref={result} id="result-title" tabIndex={-1} className="text-base font-semibold break-words outline-none">{countOf(checked.preview.rows)} in {checked.file.name}</h2>
                    </div>
                    {checked.preview.problems.length > 0
                        ? <Problems preview={checked.preview} />
                        : <Ready key={checked.file.lastModified} file={checked.file} preview={checked.preview} onCheckAgain={() => void check(checked.file)} />}
                </section>
            )}
        </CompanyLayout>
    );
}

/** A table that wraps instead of scrolling: `wide` columns wait for a wide screen. */
function Table({ label, headings, children }: { label: string; headings: readonly { name: string; wide?: boolean }[]; children: ReactNode }) {
    return (
        <table className="w-full border-y text-sm">
            <caption className="sr-only">{label}</caption>
            <thead className="bg-muted text-left">
                <tr>{headings.map(({ name, wide }) => <th key={name} scope="col" className={cn(CELL, 'h-10 font-medium text-muted-foreground', wide && WIDE)}>{name}</th>)}</tr>
            </thead>
            <tbody className="*:border-t *:align-top">{children}</tbody>
        </table>
    );
}

const CELL = 'px-3 py-2.5 first:pl-5 last:pr-5 sm:first:pl-6 sm:last:pr-6';
const WIDE = 'hidden lg:table-cell';

function More({ total }: { total: number }) {
    return total > SHOWN && <p className="px-5 py-3 text-sm text-muted-foreground sm:px-6">And {formatCount(total - SHOWN)} more.</p>;
}

function Problems({ preview }: { preview: Preview }) {
    return (
        <>
            <div className="mx-5 mb-5 rounded-md border border-warn/25 bg-warn-soft px-4 py-3 text-sm text-warn sm:mx-6">
                <p>{problemLine(preview)}, so nothing can be imported yet. Correct the file, save it, and choose it again.</p>
            </div>
            <Table label="What to put right" headings={[{ name: 'Row' }, { name: 'Column' }, { name: 'What to do' }]}>
                {preview.problems.slice(0, SHOWN).map(({ row, column, message }, index) => (
                    <tr key={`${index} ${row}`}>
                        <td className={cn(CELL, 'tabular-nums')}>{row}</td>
                        <td className={CELL}>{column}</td>
                        <td className={cn(CELL, 'max-w-prose')}>{message}</td>
                    </tr>
                ))}
            </Table>
            <More total={preview.problems.length} />
        </>
    );
}

/** A TIN that may go on to a second line between its groups: not every browser breaks after a hyphen. */
function Tin({ digits }: { digits: string }) {
    return formatTin(digits).split('-').map((group, at) => (
        <Fragment key={at}>{at > 0 && <>-<wbr /></>}{group}</Fragment>
    ));
}

function Ready({ file, preview, onCheckAgain }: { file: File; preview: Preview; onCheckAgain: () => void }) {
    const { already_there: there, sample, rows } = preview;
    const form = useForm<{ file: File; already_there: '' | 'skip' | 'add' }>({ file, already_there: '' });
    const errors = form.errors as Record<string, string | undefined>;
    const choice = form.data.already_there;
    const count = toImport(preview, choice);
    const waits = there.length > 0 && choice === '';

    function send() {
        form.transform((data) => (data.already_there === '' ? { file: data.file } : data) as typeof data);
        form.post('/contacts/import', { forceFormData: true, preserveScroll: true });
    }

    return (
        <>
            {there.length === 0 ? (
                <p className="mx-5 mb-5 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok sm:mx-6">
                    <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden /> Everything in it can be imported, and none of it is there already.
                </p>
            ) : (
                <div className="pb-5">
                    <h3 className="px-5 text-sm font-semibold sm:px-6">{there.length === 1 ? '1 row seems to be there already' : `${formatCount(there.length)} rows seem to be there already`}</h3>
                    <div className="mt-3"><There there={there} /></div>
                    <More total={there.length} />
                    <fieldset className="px-5 pt-4 sm:px-6">
                        <legend className="float-left text-sm font-medium">What should happen with {there.length === 1 ? 'it' : 'them'}?</legend>
                        <div className="clear-both grid gap-2 pt-2">
                            {([['skip', 'Skip', 'What is there stays as it is.'], ['add', 'Add anyway', 'You then have more than one with the same name or TIN.']] as const).map(([value, label, hint]) => (
                                <label key={value} htmlFor={`there-${value}`} className="flex items-start gap-2 text-sm">
                                    <input type="radio" id={`there-${value}`} name="already_there" value={value} checked={choice === value} onChange={() => form.setData('already_there', value)} className="mt-0.5 size-4 shrink-0 accent-primary" />
                                    <span>{label} <span className="text-muted-foreground">· {hint}</span></span>
                                </label>
                            ))}
                        </div>
                    </fieldset>
                </div>
            )}
            <h3 className="px-5 pb-3 text-sm font-semibold sm:px-6">{rows > sample.length ? `The first ${sample.length}` : 'What is in it'}</h3>
            <Table label="Contacts in the file" headings={[{ name: 'Row' }, { name: 'Name' }, { name: 'Kind' }, { name: 'Client or supplier', wide: true }, { name: 'TIN' }, { name: 'Contact person', wide: true }]}>
                {sample.map((contact) => (
                    <tr key={contact.row}>
                        <td className={cn(CELL, 'tabular-nums')}>{contact.row}</td>
                        <td className={cn(CELL, 'font-medium [overflow-wrap:anywhere]')}>{contact.name}</td>
                        <td className={CELL}>{kindLabel(contact.kind)}</td>
                        <td className={cn(CELL, WIDE)}>{rolesOf(contact)}</td>
                        <td className={cn(CELL, 'font-mono text-[0.8125rem] sm:whitespace-nowrap')}>{contact.tin && <Tin digits={contact.tin} />}</td>
                        <td className={cn(CELL, WIDE, '[overflow-wrap:anywhere]')}>{contact.people[0]?.name}</td>
                    </tr>
                ))}
            </Table>
            <div className="grid justify-items-start gap-3 p-5 sm:p-6">
                {errors.file && (
                    <div role="alert" className="grid justify-items-start gap-2 rounded-md border border-warn/25 bg-warn-soft px-4 py-3 text-sm text-warn">
                        <p>{errors.file}</p>
                        <Button variant="outline" size="sm" onClick={onCheckAgain}>Check the file again</Button>
                    </div>
                )}
                <Button disabled={form.processing || waits || count === 0} aria-describedby={waits ? 'import-waits' : undefined} onClick={send}>
                    {form.processing ? 'Importing…' : count === 0 ? 'Nothing to import' : `Import ${countOf(count)}`}
                </Button>
                {waits && <p id="import-waits" className="text-xs text-muted-foreground">Choose first what should happen with those already there.</p>}
            </div>
        </>
    );
}

function There({ there }: { there: AlreadyThere[] }) {
    return (
        <Table label="Rows that seem to be there already" headings={[{ name: 'Row' }, { name: 'Name' }, { name: 'Why' }]}>
            {there.slice(0, SHOWN).map((row) => (
                <tr key={row.row}>
                    <td className={cn(CELL, 'tabular-nums')}>{row.row}</td>
                    <td className={cn(CELL, 'font-medium [overflow-wrap:anywhere]')}>{row.name}</td>
                    <td className={cn(CELL, '[overflow-wrap:anywhere]')}>{whyThere(row)}</td>
                </tr>
            ))}
        </Table>
    );
}
