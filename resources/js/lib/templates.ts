// Making a Document from a template (W14.10, D-217): what the server sends,
// and what the form starts with.
import type { LinkTo, LinkType } from './links.ts';
import { typesFor } from './links.ts';

export type Template = {
    id: string;
    title: string;
    folder: string;
    number: number;
    /** The places in it that are filled, and those nobody knows. */
    places: string[];
    unknown: string[];
    asks_contact: boolean;
    asks_project: boolean;
};

/** What the places are, in words, by the part after the dot. */
const SAYS: Record<string, string> = {
    'contact.name': 'The Contact’s name',
    'contact.address': 'The address',
    'contact.tin': 'The TIN, with its dashes',
    'contact.email': 'The email address',
    'contact.phone': 'The phone number',
    'company.name': 'Your company’s name',
    today: 'The day it is made, such as 5 January 2027',
};

/** What `place` is filled with, where a Project is called `word`. */
export function filledWith(place: string, word: string): string {
    return SAYS[place] ?? (place.endsWith('.code') ? `The ${word}’s code` : `The ${word}’s name`);
}

/** A place as it is written in Word. */
export function written(place: string): string {
    return `{{${place}}}`;
}

/** What a template asks for, in a line under its title. */
export function asksFor({ asks_contact, asks_project }: Pick<Template, 'asks_contact' | 'asks_project'>, word: string): string {
    if (asks_contact && asks_project) return `Asks for one Contact and one ${word}`;
    return asks_contact ? 'Asks for one Contact' : `Asks for one ${word}`;
}

/** The address of `path` for the Contact or Project someone came from. */
export function forRecord(path: string, { contact, project }: { contact: string | null; project: string | null }): string {
    const whom = new URLSearchParams();
    if (contact) whom.set('contact', contact);
    if (project) whom.set('project', project);
    const query = whom.toString();
    return query ? `${path}?${query}` : path;
}

/** The type to start with: the only one there is for `to`. */
export function onlyType(types: readonly LinkType[], to: LinkTo): string {
    const fitting = typesFor(types, to);
    return fitting.length === 1 ? (fitting[0]?.id ?? '') : '';
}
