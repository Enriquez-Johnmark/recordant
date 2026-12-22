// Contacts (W6.1, D-163): what the server sends of them, and the address of
// their list.
import type { Who } from './document-page.ts';
import { formatCount, formatTin } from './format.ts';

export type ContactKind = 'organisation' | 'person' | 'agency';

export const KINDS = [
    { value: 'organisation', label: 'Organisation' },
    { value: 'person', label: 'Person' },
    { value: 'agency', label: 'Government agency' },
] as const satisfies readonly { value: ContactKind; label: string }[];

export function kindLabel(kind: ContactKind): string {
    return KINDS.find(({ value }) => value === kind)?.label ?? kind;
}

export type ContactPerson = { name: string; job: string | null; email: string | null; phone: string | null };

/** What a Contact holds. */
export type Card = {
    name: string;
    kind: ContactKind;
    client: boolean;
    supplier: boolean;
    /** Digits only; none too when the person is not given it. */
    tin: string | null;
    address: string | null;
    email: string | null;
    phone: string | null;
    people: ContactPerson[];
};

export type Contact = Card & {
    id: string;
    revision: number;
    tin_recorded: boolean;
    added_at: string;
    added_by: Who;
    imported: boolean;
};

export type ListedContact = Pick<Card, 'name' | 'kind' | 'client' | 'supplier' | 'tin' | 'email' | 'phone'> & { id: string; tin_recorded: boolean };

export type AskedContacts = { q: string | null; kind: ContactKind | null; role: 'client' | 'supplier' | null };

export type ContactsPanel = {
    asked: AskedContacts;
    contacts: ListedContact[];
    page: number;
    per_page: number;
    total: number;
    any: boolean;
};

/** The list's address; what is blank, and the first page, are left out. */
export function contactsUrl(asked: { [Key in keyof AskedContacts]?: string | null }, page = 1): string {
    const query = new URLSearchParams();
    for (const key of ['q', 'kind', 'role'] as const) {
        const value = asked[key]?.trim();
        if (value) query.set(key, value);
    }
    if (page > 1) query.set('page', String(page));
    return query.size === 0 ? '/contacts' : `/contacts?${query}`;
}

export function countOf(contacts: number): string {
    return contacts === 1 ? '1 Contact' : `${formatCount(contacts)} Contacts`;
}

/** What a Contact is to the company: "Client and supplier"; none when neither. */
export function rolesOf({ client, supplier }: Pick<Card, 'client' | 'supplier'>): string | null {
    if (client && supplier) return 'Client and supplier';
    if (client) return 'Client';
    return supplier ? 'Supplier' : null;
}

/** The TIN in words, for someone who may not be given it too. */
export function tinLine({ tin, tin_recorded }: Pick<Contact, 'tin' | 'tin_recorded'>): string | null {
    if (tin !== null) return formatTin(tin);
    return tin_recorded ? 'On record' : null;
}

/** The Contact as its form holds it: '' is nothing. */
export type ContactForm = {
    revision: number | null;
    name: string;
    kind: ContactKind | '';
    client: boolean;
    supplier: boolean;
    tin: string;
    address: string;
    email: string;
    phone: string;
    people: PersonForm[];
    anyway: boolean;
};

/** `key` tells the rows of the form apart and means nothing to the server. */
export type PersonForm = { key: number; name: string; job: string; email: string; phone: string };

export const emptyPerson = (key: number): PersonForm => ({ key, name: '', job: '', email: '', phone: '' });

export function contactForm(contact: Contact | null): ContactForm {
    return {
        revision: contact?.revision ?? null,
        name: contact?.name ?? '',
        kind: contact?.kind ?? '',
        client: contact?.client ?? false,
        supplier: contact?.supplier ?? false,
        tin: contact?.tin ? formatTin(contact.tin) : '',
        address: contact?.address ?? '',
        email: contact?.email ?? '',
        phone: contact?.phone ?? '',
        people: (contact?.people ?? []).map((person, key) => ({
            key, name: person.name, job: person.job ?? '', email: person.email ?? '', phone: person.phone ?? '',
        })),
        anyway: false,
    };
}
