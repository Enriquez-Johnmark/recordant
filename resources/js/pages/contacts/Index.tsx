// The Contacts page (W6.1, D-163): everyone the company deals with, by
// name. What the list is asked for lives in its address. Everyone who works
// in the company sees it; "New Contact" is for those who can file
// Documents, importing and the deleted ones for company admins.
import { Head, Link, router, usePage } from '@inertiajs/react';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import { type FormEvent, type ReactNode, useCallback, useRef, useState } from 'react';
import { ContactForm } from '@/components/contact-form';
import { FlashStatus } from '@/components/flash-status';
import { InPlace, useOneOpen } from '@/components/in-place';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import CompanyLayout from '@/layouts/CompanyLayout';
import { type AskedContacts, type ContactsPanel, contactsUrl, countOf, kindLabel, KINDS, type ListedContact, rolesOf, tinLine } from '@/lib/contacts';
import { formatCount } from '@/lib/format';
import type { SharedProps } from '@/types';

/** A Select cannot hold an empty value, so "any" stands for none. */
const ANY = 'any';

export default function Index({ panel, can_change: canChange }: { panel: ContactsPanel; can_change: boolean }) {
    const { auth } = usePage<SharedProps>().props;
    const heading = useRef<HTMLHeadingElement>(null);
    const { open, toggle, close } = useOneOpen<'new'>(useCallback(() => heading.current, []));

    return (
        <CompanyLayout>
            <Head title="Contacts" />

            <header className="flex flex-wrap items-start justify-between gap-x-6 gap-y-4">
                <div className="min-w-0">
                    <h1 ref={heading} tabIndex={-1} className="text-2xl font-semibold tracking-tight outline-none">Contacts</h1>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">The organisations, people and agencies your company deals with.</p>
                </div>
                {(canChange || auth.can.admin) && (
                    <div className="flex flex-wrap gap-2">
                        {canChange && <Button aria-expanded={open === 'new'} onClick={() => toggle('new')}>New Contact</Button>}
                        {auth.can.admin && <Button variant="outline" asChild><Link href="/contacts/import">Import from CSV</Link></Button>}
                        {auth.can.admin && <Button variant="ghost" asChild><Link href="/contacts/deleted">Deleted Contacts</Link></Button>}
                    </div>
                )}
            </header>

            {open === 'new' && <InPlace as="h2" title="New Contact" onClose={close}><ContactForm contact={null} onClose={close} /></InPlace>}
            <FlashStatus />

            {panel.any ? <List panel={panel} /> : (
                <section className="mt-8 max-w-prose rounded-lg border bg-card p-6">
                    <h2 className="text-base font-semibold">No Contacts yet</h2>
                    <p className="mt-1 text-sm text-muted-foreground">
                        {auth.can.admin ? 'Add your clients, suppliers and agencies one by one, or import them from a CSV file.'
                            : canChange ? 'Add your clients, suppliers and agencies here.' : 'Clients, suppliers and agencies appear here once someone adds them.'}
                    </p>
                </section>
            )}
        </CompanyLayout>
    );
}

function List({ panel }: { panel: ContactsPanel }) {
    const { asked, contacts, total } = panel;
    const summary = useRef<HTMLParagraphElement>(null);
    const filtered = asked.q !== null || asked.kind !== null || asked.role !== null;

    function clear() {
        router.get('/contacts', {}, { preserveState: true, preserveScroll: true, onSuccess: () => summary.current?.focus() });
    }

    return (
        <section aria-label="All Contacts" className="@container mt-8 rounded-lg border bg-card">
            <Search asked={asked} />
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-t px-5 py-3 sm:px-6">
                <p ref={summary} tabIndex={-1} aria-live="polite" className="rounded-sm text-sm font-medium tabular-nums outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50">
                    {filtered ? `${countOf(total)} ${total === 1 ? 'matches' : 'match'}` : countOf(total)}
                </p>
                {filtered && <Button variant="ghost" size="xs" onClick={clear}>Clear search and filters</Button>}
            </div>
            {total === 0 ? (
                <div className="border-t p-5 sm:p-6">
                    <h2 className="text-base font-semibold">No Contact matches</h2>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">Search for part of a name, the name of a contact person, or the start of a TIN.</p>
                </div>
            ) : (
                <>
                    <Rows contacts={contacts} />
                    <Stack contacts={contacts} />
                    <Pages panel={panel} />
                </>
            )}
        </section>
    );
}

function Search({ asked }: { asked: AskedContacts }) {
    const [text, setText] = useState(asked.q ?? '');
    const [applied, setApplied] = useState(asked);

    // A new list came back: the box shows what was searched for.
    if (applied !== asked) {
        setApplied(asked);
        setText(asked.q ?? '');
    }

    /** What is chosen applies at once, with what is typed. */
    function show(change: { [Key in keyof AskedContacts]?: string | null } = {}) {
        router.get(contactsUrl({ ...asked, q: text, ...change }), {}, { preserveState: true, preserveScroll: true });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        show();
    }

    const choice = (key: 'kind' | 'role', label: string, any: string, options: readonly { value: string; label: string }[]) => (
        <div className="grid min-w-0 gap-1.5">
            <Label htmlFor={`contacts-${key}`}>{label}</Label>
            <Select value={asked[key] ?? ANY} onValueChange={(value) => show({ [key]: value === ANY ? null : value })}>
                <SelectTrigger id={`contacts-${key}`} className="w-full"><SelectValue /></SelectTrigger>
                <SelectContent>
                    <SelectItem value={ANY}>{any}</SelectItem>
                    {options.map((option) => <SelectItem key={option.value} value={option.value}>{option.label}</SelectItem>)}
                </SelectContent>
            </Select>
        </div>
    );

    return (
        <search aria-label="Contacts"><form onSubmit={submit} className="grid grid-cols-2 items-end gap-3 px-5 py-4 sm:px-6 @2xl:grid-cols-[minmax(0,1fr)_auto_12rem_12rem]">
            <div className="col-span-2 grid min-w-0 gap-1.5 @2xl:col-span-1">
                <Label htmlFor="contacts-q">Name or TIN</Label>
                <Input id="contacts-q" type="search" maxLength={200} autoComplete="off" value={text} onChange={(e) => setText(e.target.value)} />
            </div>
            <Button type="submit" variant="outline" className="col-span-2 justify-self-start @2xl:col-span-1">Search</Button>
            {choice('kind', 'Kind', 'Any kind', KINDS)}
            {choice('role', 'Client or supplier', 'Either', [{ value: 'client', label: 'Clients' }, { value: 'supplier', label: 'Suppliers' }])}
        </form></search>
    );
}

function Name({ contact }: { contact: ListedContact }) {
    return <Link href={`/contacts/${contact.id}`} className="rounded-sm font-medium break-words underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{contact.name}</Link>;
}

/** Nothing recorded, said once and quietly. */
function Blank() {
    return <span className="text-muted-foreground"><span aria-hidden>–</span><span className="sr-only">Not recorded</span></span>;
}

function Tin({ contact }: { contact: ListedContact }) {
    const line = tinLine(contact);
    if (line === null) return <Blank />;
    return contact.tin === null ? <span className="text-muted-foreground">{line}</span> : <span className="font-mono text-[0.8125rem]">{line}</span>;
}

/** The list as a table, where there is room for one. */
function Rows({ contacts }: { contacts: ListedContact[] }) {
    return (
        <div className="relative hidden overflow-x-auto border-t @2xl:block">
            <table className="w-full text-sm">
                <caption className="sr-only">Contacts by name</caption>
                <thead className="bg-muted text-left">
                    <tr className="border-b">
                        {['Name', 'Kind', 'Client or supplier', 'TIN', 'Email and phone'].map((label) => (
                            <th key={label} scope="col" className="h-10 px-3 font-medium whitespace-nowrap text-muted-foreground first:pl-5 last:pr-5 sm:first:pl-6 sm:last:pr-6">{label}</th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {contacts.map((contact) => (
                        <tr key={contact.id} className="border-b align-top transition-colors last:border-0 hover:bg-muted/50">
                            <td className="min-w-48 py-3 pr-3 pl-5 sm:pl-6"><Name contact={contact} /></td>
                            <td className="px-3 py-3 whitespace-nowrap">{kindLabel(contact.kind)}</td>
                            <td className="px-3 py-3 whitespace-nowrap">{rolesOf(contact) ?? <Blank />}</td>
                            <td className="px-3 py-3 whitespace-nowrap"><Tin contact={contact} /></td>
                            <td className="min-w-40 py-3 pr-5 pl-3 sm:pr-6">
                                {contact.email && <p className="break-all">{contact.email}</p>}
                                {contact.phone && <p className="break-words tabular-nums">{contact.phone}</p>}
                                {!contact.email && !contact.phone && <Blank />}
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

/** The same list on a narrow screen: each Contact's facts under its name. */
function Stack({ contacts }: { contacts: ListedContact[] }) {
    return (
        <ul aria-label="Contacts by name" className="divide-y border-t @2xl:hidden">
            {contacts.map((contact) => (
                <li key={contact.id} className="grid gap-1 px-5 py-4 text-sm sm:px-6">
                    <Name contact={contact} />
                    <p className="text-muted-foreground">{[kindLabel(contact.kind), rolesOf(contact)].filter(Boolean).join(' · ')}</p>
                    {contact.tin_recorded && <p className="text-muted-foreground">TIN <Tin contact={contact} /></p>}
                    {(contact.email ?? contact.phone) && <p className="break-words text-muted-foreground tabular-nums">{[contact.email, contact.phone].filter(Boolean).join(' · ')}</p>}
                </li>
            ))}
        </ul>
    );
}

function Pages({ panel }: { panel: ContactsPanel }) {
    const { asked, contacts, page, per_page: perPage, total } = panel;
    const pages = Math.ceil(total / perPage);
    if (pages <= 1) return null;
    const first = (page - 1) * perPage + 1;
    const step = (label: string, to: number, content: ReactNode) => (to < 1 || to > pages
        ? <Button variant="outline" size="sm" disabled key={label}>{content}</Button>
        : <Button variant="outline" size="sm" asChild key={label}><Link href={contactsUrl(asked, to)} preserveState>{content}</Link></Button>);
    return (
        <nav aria-label="Pages of the list" className="flex flex-wrap items-center justify-between gap-3 border-t px-5 py-3 sm:px-6">
            <p className="text-sm text-muted-foreground tabular-nums">{first} to {first + contacts.length - 1} of {formatCount(total)}<span className="sr-only">, page {page} of {pages}</span></p>
            <div className="flex gap-2">
                {step('Previous', page - 1, <><ChevronLeft aria-hidden />Previous</>)}
                {step('Next', page + 1, <>Next<ChevronRight aria-hidden /></>)}
            </div>
        </nav>
    );
}
