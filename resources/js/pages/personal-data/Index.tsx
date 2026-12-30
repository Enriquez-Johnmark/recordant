// The Personal data page (W11.4, D-215): when someone asks what the company
// holds about them, or asks for it to be erased. An admin types how the
// person is written and gets everything that names them, as far as that admin
// can open it. One line always says what is not in it, whether or not there
// is any (D-056). What is typed is in no address (D-067), and reloading the
// page empties it.
import { Head, Link, router } from '@inertiajs/react';
import { CircleAlert, CircleCheck, Download } from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { EntryTime, EntryWords } from '@/components/entry-words';
import { FieldError } from '@/components/field-error';
import { FlashStatus } from '@/components/flash-status';
import { useProjectWord } from '@/components/project-parts';
import { useReentry } from '@/components/reentry-dialog';
import { SettingsTabs } from '@/components/settings-tabs';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import CompanyLayout from '@/layouts/CompanyLayout';
import { fileName } from '@/lib/activity';
import { answered } from '@/lib/answers';
import { companyHeaders } from '@/lib/company';
import { kindLabel } from '@/lib/contacts';
import { closedLine, type Fact, pageLine, periodLine, valueLine } from '@/lib/facts';
import { formatCount, formatDate } from '@/lib/format';
import { erasable, type Found, foundLine, type FoundEntry, moreLine, reportRefusal } from '@/lib/personal-data';
import { save } from '@/lib/save';
import { firstErrors, xsrfToken } from '@/lib/webauthn';

type Props = { found: Found | null; most: number; most_names: number; most_at_once: number };

export default function Index({ most, most_names, most_at_once }: Props) {
    const projects = useProjectWord();
    const [names, setNames] = useState('');
    // Kept here, for only the answer to a search has it: typing a password or
    // erasing draws the page again without it.
    const [found, setFound] = useState<Found | null>(null);
    /** What it was made from. */
    const [asked, setAsked] = useState('');
    const [problem, setProblem] = useState<string | null>(null);
    const [busy, setBusy] = useState(false);
    const summary = useRef<HTMLHeadingElement>(null);
    useEffect(() => {
        if (found) summary.current?.focus();
    }, [found]);

    function find(text: string) {
        setProblem(null);
        router.post('/personal-data', { names: text }, {
            preserveState: true,
            preserveScroll: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onError: (errors) => setProblem(errors.names ?? null),
            onSuccess: (page) => {
                setAsked(text);
                setFound((page.props as unknown as Props).found);
            },
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        find(names);
    }

    const more = found && moreLine(found, most);
    return (
        <CompanyLayout>
            <Head title="Personal data" />
            <h1 className="text-2xl font-semibold tracking-tight">Company settings</h1>
            <p className="mt-1 text-sm text-muted-foreground">When someone asks what you hold about them, or asks you to erase it.</p>
            <SettingsTabs current="/personal-data" />
            <FlashStatus />

            <section aria-labelledby="find-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
                <h2 id="find-title" className="text-base font-semibold">Find a person</h2>
                <form onSubmit={submit} noValidate aria-busy={busy} className="mt-4 grid max-w-prose gap-4">
                    <div className="grid gap-1.5">
                        <Label htmlFor="names">Name, email, phone or TIN</Label>
                        <Textarea id="names" rows={3} maxLength={1100} autoComplete="off" value={names} aria-invalid={problem ? true : undefined} aria-describedby="names-hint"
                            onChange={(event) => setNames(event.target.value)} />
                        <div id="names-hint">
                            {problem ? <FieldError message={problem} /> : (
                                <p className="text-xs text-muted-foreground">
                                    One on each line, up to {most_names}: “Juan dela Cruz”, then “J. dela Cruz”. Every word of a line must be there, in any order. What you type is not recorded.
                                </p>
                            )}
                        </div>
                    </div>
                    <div><Button type="submit" disabled={busy}>{busy ? 'Looking…' : 'Find'}</Button></div>
                </form>
            </section>

            {found && (
                <section aria-labelledby="found-title" className="@container mt-6 rounded-lg border bg-card">
                    <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-4 p-5 sm:p-6">
                        <div className="max-w-prose min-w-0 flex-1 basis-80">
                            <h2 id="found-title" ref={summary} tabIndex={-1} className="text-base font-semibold outline-none">{foundLine(found, projects)}</h2>
                            <p className="mt-1 text-sm text-muted-foreground">
                                Someone else may have the same name, so look at each. This leaves out files still in the Inbox and Confidential folders you can’t open. Whoever manages such a Folder can look there with Search.
                            </p>
                            {more && <p className="mt-2 text-sm">{more}</p>}
                        </div>
                        <Report names={asked} />
                    </div>
                    <Records found={found} />
                    {found.facts.length > 0 && <Facts key={`facts ${asked}`} facts={found.facts} onErased={() => find(asked)} />}
                    {found.entries.length > 0 && <Entries key={asked} entries={found.entries} most={most_at_once} onErased={() => find(asked)} />}
                </section>
            )}

            <section aria-labelledby="erase-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
                <h2 id="erase-title" className="text-base font-semibold">When they ask you to erase it</h2>
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                    You may have to keep some of it, such as records for the BIR. Ask your lawyer when in doubt. For what may go:
                </p>
                <ul className="mt-3 grid max-w-prose list-disc gap-1.5 pl-5 text-sm text-muted-foreground marker:text-border">
                    <li><span className="font-medium text-foreground">Documents:</span> move each to Trash, then delete it permanently from there and choose the erasure request as the reason.</li>
                    <li><span className="font-medium text-foreground">Contacts:</span> delete the Contact, then erase it from <Link href="/contacts/deleted" className="text-foreground underline underline-offset-4">Deleted Contacts</Link>.</li>
                    <li><span className="font-medium text-foreground">Facts:</span> find the person here, then erase each. One also goes when the last Document that says it is deleted for good.</li>
                    <li><span className="font-medium text-foreground">The Activity log:</span> find the person here, then choose the entries. The log keeps that something happened, when and by whom.</li>
                    <li>What is on <Link href="/legal-holds" className="text-foreground underline underline-offset-4">legal hold</Link> stays until the hold is released.</li>
                    <li>Our backups lose it within 120 days.</li>
                </ul>
            </section>
        </CompanyLayout>
    );
}

/** The button for the report as a file, and what became of it. */
function Report({ names }: { names: string }) {
    const reentry = useReentry();
    const [busy, setBusy] = useState(false);
    const [result, setResult] = useState<{ made: boolean; says: string } | null>(null);

    async function make() {
        setBusy(true);
        setResult(null);
        try {
            const answer = await fetch('/personal-data/download', {
                method: 'POST',
                credentials: 'same-origin',
                headers: { Accept: 'application/json', 'Content-Type': 'application/json', 'X-XSRF-TOKEN': xsrfToken(), ...companyHeaders() },
                body: JSON.stringify({ names }),
            });
            if (answer.ok) {
                save(await answer.blob(), fileName(answer.headers.get('content-disposition')));
                setResult({ made: true, says: 'Downloaded. The Activity log says that you did, not whom it is about.' });
                return;
            }
            const detail: unknown = answered(await answer.json().catch(() => null));
            const errors = firstErrors(detail);
            if (!reentry.askIfNeeded(errors, () => void make())) setResult({ made: false, says: reportRefusal(answer.status, detail, errors) });
        } catch {
            setResult({ made: false, says: reportRefusal(0, null, {}) });
        } finally {
            setBusy(false);
        }
    }

    const Icon = result?.made ? CircleCheck : CircleAlert;
    return (
        <>
            <Button type="button" variant="outline" disabled={busy} onClick={() => void make()}>
                <Download aria-hidden /> {busy ? 'Making the file…' : 'Download as CSV'}
            </Button>
            <output aria-live="polite" className={result ? 'block w-full' : 'sr-only'}>
                {result && (
                    <p className={`flex items-start gap-2 rounded-md border px-4 py-3 text-sm ${result.made ? 'border-ok/25 bg-ok-soft text-ok' : 'border-destructive/25 bg-danger-soft text-destructive'}`}>
                        <Icon className="mt-0.5 size-4 shrink-0" aria-hidden />{result.says}
                    </p>
                )}
            </output>
            {reentry.dialog}
        </>
    );
}

/** Everything but the log: each kind under its own heading, when there is any. */
function Records({ found }: { found: Found }) {
    const projects = useProjectWord();
    return (
        <>
            <Group title="Documents" show={found.documents.length > 0}>
                {found.documents.map((one) => (
                    <Item key={one.id} href={`/documents/${one.id}`} name={one.title} details={[one.type_name, one.folder]}
                        times={[one.opened_at && `Last opened ${formatDate(one.opened_at)}`, one.changed_at && `Last changed ${formatDate(one.changed_at)}`]} />
                ))}
            </Group>
            <Group title="In Trash" show={found.trash.length > 0}>
                {found.trash.map((one) => <Item key={one.id} href="/trash" name={one.number === null ? one.title : `v${one.number} of ${one.title}`} details={[one.folder]} />)}
            </Group>
            <Group title="Contacts" show={found.contacts.length > 0}>
                {found.contacts.map((one) => (
                    <Item key={one.id} href={one.deleted ? '/contacts/deleted' : `/contacts/${one.id}`} name={one.name}
                        details={[kindLabel(one.kind), one.among_people && 'Among its people', one.deleted && 'Deleted']} />
                ))}
            </Group>
            <Group title={projects.many} show={found.projects.length > 0}>
                {found.projects.map((one) => (
                    <Item key={one.id} href={one.deleted ? '/projects/deleted' : `/projects/${one.id}`} name={one.name} details={[one.code, one.deleted && 'Deleted']} />
                ))}
            </Group>
            <Group title="Comments" show={found.comments.length > 0}>
                {found.comments.map((one) => <Item key={one.id} href={`/documents/${one.document}`} name={one.title} details={[`${one.by}: ${one.says}`]} times={[formatDate(one.at)]} />)}
            </Group>
            <Group title="Requests" show={found.requests.length > 0}>
                {found.requests.map((one) => <Item key={one.id} href={`/${one.to}s/${one.record}`} name={one.name} details={[`Asked for: ${one.needed}`]} times={[formatDate(one.at)]} />)}
            </Group>
            <Group title="Legal holds" show={found.holds.length > 0}>
                {found.holds.map((one) => <Item key={one.id} href="/legal-holds" name={one.name} details={[one.reason]} />)}
            </Group>
            <Group title="Kept longer" show={found.kept_longer.length > 0}>
                {found.kept_longer.map((one) => <Item key={one.document} href={`/documents/${one.document}`} name={one.title} details={[one.reason]} />)}
            </Group>
            <Group title="Share links" show={found.share_links.length > 0}>
                {found.share_links.map((one, index) => <Item key={index} href={`/documents/${one.document}`} name={one.title} details={[`For ${one.for_whom}`]} />)}
            </Group>
            <Group title="Upload links" show={found.upload_links.length > 0}>
                {found.upload_links.map((one) => <Item key={one.id} href="/upload-links" name={one.for_whom ?? 'An upload link'} details={one.needed ? [`Asked for: ${one.needed}`] : []} />)}
            </Group>
            <Group title="Senders of files" show={found.mail_senders.length > 0}>
                {found.mail_senders.map((one) => <Item key={one.email} href="/scan-to-email" name={one.email} details={[one.approved ? 'Approved to send files by email' : 'Sent files by email', ...(one.messages > 0 ? [one.messages === 1 ? '1 email' : `${formatCount(one.messages)} emails`] : [])]} />)}
            </Group>
            <Group title="Folder names" show={found.folders.length > 0}>
                {found.folders.map((one) => <Item key={one.id} href={`/folders?folder=${one.id}`} name={one.path} details={[]} />)}
            </Group>
            <Group title="Members" show={found.members.length > 0}>
                {found.members.map((one) => <Item key={one.id} href={`/activity?person=${one.id}`} name={one.name} details={[one.email, 'Their own activity is on the Activity page']} />)}
            </Group>
            <Group title="Outside the company" show={found.outside.length > 0}>
                {found.outside.map((one) => <Item key={one.id} href="/people/outside" name={one.name} details={[one.email, 'In your client portal, now or before']} />)}
            </Group>
        </>
    );
}

function Group({ title, show, children }: { title: string; show: boolean; children: ReactNode }) {
    if (!show) return null;
    return (
        <section aria-label={title} className="border-t px-5 py-4 sm:px-6">
            <h3 className="text-sm font-semibold">{title}</h3>
            <ul className="mt-2 grid gap-3">{children}</ul>
        </section>
    );
}

type Line = string | false | null;

function Item({ href, name, details, times = [] }: { href: string; name: string; details: Line[]; times?: Line[] }) {
    const said = (lines: Line[]) => lines.filter(Boolean).join(' · ');
    return (
        <li className="grid gap-x-6 text-sm @2xl:grid-cols-[minmax(0,1fr)_auto]">
            <div className="min-w-0">
                <Link href={href} className="rounded-sm font-medium break-words underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{name}</Link>
                <p className="text-xs break-words text-muted-foreground">{said(details)}</p>
            </div>
            {said(times) && <p className="text-xs text-muted-foreground tabular-nums @2xl:text-right">{said(times)}</p>}
        </li>
    );
}

/** What Documents say of them, each of which can be erased (W14.12). */
function Facts({ facts, onErased }: { facts: Fact[]; onErased: () => void }) {
    const reentry = useReentry();
    const [asking, setAsking] = useState<string | null>(null);
    const [busy, setBusy] = useState(false);
    const [refusal, setRefusal] = useState<string | null>(null);

    function erase(id: string) {
        setRefusal(null);
        router.post(`/personal-data/facts/${id}/erase`, {}, {
            preserveState: true,
            preserveScroll: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onSuccess: () => {
                setAsking(null);
                onErased();
            },
            onError: (errors) => {
                if (!reentry.askIfNeeded(errors, () => erase(id))) setRefusal(errors.fact ?? 'It was not erased. Try again.');
            },
        });
    }

    return (
        <section aria-label="Facts" className="border-t px-5 py-4 sm:px-6">
            <h3 className="text-sm font-semibold">Facts</h3>
            <ul className="mt-2 grid gap-4">
                {facts.map((fact) => (
                    <li key={fact.id} className="grid gap-x-6 gap-y-2 text-sm @2xl:grid-cols-[minmax(0,1fr)_auto]">
                        <div className="min-w-0">
                            <p className="break-words"><span className="font-medium">{fact.name}:</span> {valueLine(fact)}</p>
                            <p className="text-xs break-words text-muted-foreground tabular-nums">{[`About ${fact.about.name}`, periodLine(fact), closedLine(fact)].filter(Boolean).join(' · ')}</p>
                            <p className="text-xs break-words text-muted-foreground">
                                {fact.sources.map((source, place) => (
                                    <span key={`${source.document} ${source.number} ${source.page}`}>
                                        {place > 0 && ', '}{pageLine(source)} of <Link href={`/documents/${source.document}`} className="text-foreground underline underline-offset-4">{source.title}</Link>
                                    </span>
                                ))}
                            </p>
                        </div>
                        {asking !== fact.id && <div><Button variant="outline" size="sm" aria-label={`Erase the Fact ${fact.name}: ${valueLine(fact)}`} onClick={() => setAsking(fact.id)}>Erase</Button></div>}
                        {asking === fact.id && (
                            <fieldset ref={toTheQuestion} tabIndex={-1} aria-label="Erase this Fact?" className="grid gap-3 outline-none @2xl:col-span-2">
                                <p className="max-w-prose"><span className="font-medium">Erase this Fact?</span> Its words are gone for good, here and in the Activity log. The Documents that say it stay as they are.</p>
                                <div className="flex flex-wrap gap-2">
                                    <Button variant="destructive" disabled={busy} onClick={() => erase(fact.id)}>{busy ? 'Erasing…' : 'Erase Fact'}</Button>
                                    <Button variant="ghost" disabled={busy} onClick={() => setAsking(null)}>Cancel</Button>
                                </div>
                                {refusal && <p role="alert" className="text-destructive">{refusal}</p>}
                            </fieldset>
                        )}
                    </li>
                ))}
            </ul>
            {reentry.dialog}
        </section>
    );
}

/** The button that asked is gone, so the focus goes to what it opened. */
const toTheQuestion = (question: HTMLElement | null) => question?.focus();

/** The log entries, some or all of whose details can be erased. */
function Entries({ entries, most, onErased }: { entries: FoundEntry[]; most: number; onErased: () => void }) {
    const reentry = useReentry();
    const [chosen, setChosen] = useState<string[]>([]);
    const [asking, setAsking] = useState(false);
    const [busy, setBusy] = useState(false);
    const [refusal, setRefusal] = useState<string | null>(null);
    const all = erasable(entries, most);
    const every = all.length > 0 && all.every((id) => chosen.includes(id));
    const words = chosen.length === 1 ? '1 entry' : `${chosen.length} entries`;

    function erase() {
        setRefusal(null);
        router.post('/personal-data/erase', { entries: chosen }, {
            preserveState: true,
            preserveScroll: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onSuccess: () => {
                setChosen([]);
                setAsking(false);
                onErased();
            },
            onError: (errors) => {
                if (!reentry.askIfNeeded(errors, erase)) setRefusal(errors.entries ?? 'Nothing was erased. Try again.');
            },
        });
    }

    return (
        <section aria-label="Activity log" className="border-t">
            <div className="px-5 pt-4 sm:px-6">
                <h3 className="text-sm font-semibold">Activity log</h3>
                <p className="mt-1 max-w-prose text-xs text-muted-foreground">
                    Entries whose details name the person. An entry about someone’s rights, about an export or about something on legal hold can’t be chosen: its details stay.
                </p>
                {all.length > 0 && (
                    <div className="mt-3 flex items-center gap-2.5">
                        <input id="every" type="checkbox" checked={every} className="size-4 shrink-0 accent-primary"
                            onChange={() => setChosen(every ? [] : all)} />
                        <Label htmlFor="every">Choose {all.length === most ? `the first ${most}` : 'all'}</Label>
                    </div>
                )}
            </div>
            <ol aria-label="Entries, newest first" className="mt-3 divide-y border-t">
                {entries.map((entry) => (
                    <li key={entry.id} className="grid grid-cols-[1rem_minmax(0,1fr)] gap-x-3 px-5 py-3 text-sm sm:px-6">
                        {entry.erasable ? (
                            <input type="checkbox" checked={chosen.includes(entry.id)} aria-labelledby={`entry-${entry.id}`} className="mt-0.5 size-4 accent-primary"
                                disabled={!chosen.includes(entry.id) && chosen.length >= most}
                                onChange={(event) => setChosen((now) => (event.target.checked ? [...now, entry.id] : now.filter((id) => id !== entry.id)))} />
                        ) : <span />}
                        <div id={`entry-${entry.id}`} className="grid min-w-0 gap-1">
                            <div className="max-w-prose"><EntryWords told={entry} /></div>
                            <p className="text-xs break-words text-muted-foreground tabular-nums">
                                {entry.about && <>{entry.about.name} · </>}<EntryTime at={entry.at} />
                            </p>
                        </div>
                    </li>
                ))}
            </ol>
            {chosen.length > 0 && (
                <div className={`border-t bg-card px-5 py-4 sm:px-6 ${asking ? '' : 'sticky bottom-0'}`}>
                    {asking ? (
                        <fieldset ref={toTheQuestion} tabIndex={-1} aria-label={`Erase the details of ${words}?`} className="grid gap-3 outline-none">
                            <p className="max-w-prose text-sm">
                                <span className="font-medium">Erase the details of {words}?</span> The names and values in them are gone for good. That it happened, when and by whom stays. An export of the company made before can no longer be downloaded.
                            </p>
                            <div className="flex flex-wrap gap-2">
                                <Button variant="destructive" disabled={busy} onClick={erase}>{busy ? 'Erasing…' : 'Erase details'}</Button>
                                <Button variant="ghost" disabled={busy} onClick={() => setAsking(false)}>Cancel</Button>
                            </div>
                        </fieldset>
                    ) : <Button variant="outline" onClick={() => setAsking(true)}>Erase details of {words}</Button>}
                    {refusal && <p role="alert" className="mt-3 max-w-prose text-sm text-destructive">{refusal}</p>}
                </div>
            )}
            {reentry.dialog}
        </section>
    );
}
