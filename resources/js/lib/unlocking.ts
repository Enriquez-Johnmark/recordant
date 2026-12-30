// What is said of a file that opens only with a password (W14.7, D-219).

export type UnlockReason = 'wrong_password' | 'virus' | 'unreadable' | 'too_large' | 'too_late';

/** `virus`: the one found in it, after which nobody is given the file. `signed`: a PDF with a signature, of which no copy is made. */
export type Unlock = { state: 'none' | 'waiting' | 'ready' | 'failed' | 'removing'; reason: UnlockReason | null; virus: string | null; signed: boolean };

/** Why there is no unlocked copy, for whoever may try again. */
export function whyNotUnlocked(reason: UnlockReason | null): string | null {
    switch (reason) {
        case 'wrong_password':
            return 'That password does not open this file. Check capital letters and spaces, and try again.';
        case 'unreadable':
            return 'The file could not be unlocked: it may be damaged, or locked in a way we don’t know.';
        case 'too_large':
            return 'The file is too large, or packed too deeply, to be unlocked and checked here.';
        case 'too_late':
            return 'The file could not be unlocked just now. Give the password again.';
        // Said beside the file, to everyone.
        case 'virus':
        case null:
            return null;
    }
}

export const NO_UNLOCKED_COPY = 'This PDF contains a digital signature, so no unlocked copy is made of it. Download it and open it with its password.';

/** What everyone is told of a file with a virus: found when it was unlocked, or while it was stored (W16.8, D-257). */
export function virusInside(virus: string, unlock: Unlock | null): string {
    if (!unlock?.virus) return `A virus was found in this file (${virus}), so nobody can download it. New viruses become known after a file has arrived, so we look again every night.`;
    return `A virus was found in this file when it was unlocked (${virus}), so nobody can download it.`;
}
