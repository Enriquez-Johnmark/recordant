import type { Unchecked } from '@/types';

/** What to say of a file that was let in without a complete check (W3.3, D-193). */
export function uncheckedLine(unchecked: NonNullable<Unchecked>) {
    return unchecked === 'password' ? 'Encrypted' : 'Not fully checked';
}

/** What it means for whoever opens it. `lookedInto`: someone gave the password since, and what is inside was checked (W14.7). */
export function uncheckedMeaning(unchecked: NonNullable<Unchecked>, lookedInto = false) {
    if (unchecked === 'password' && lookedInto) return 'It opens only with a password. An admin let it in before anyone could look inside.';
    return unchecked === 'password'
        ? 'It opens only with a password, so it could not be checked for viruses. An admin accepted that.'
        : 'It could not be checked for viruses completely. An admin accepted that.';
}

/** Why an admin is asked about a held file. */
export function heldLine(why: NonNullable<Unchecked>) {
    return why === 'password' ? 'It opens only with a password, so it can’t be checked for viruses.' : 'It is too large or packed too deeply to be checked completely.';
}
