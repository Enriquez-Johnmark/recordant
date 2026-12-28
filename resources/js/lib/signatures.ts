import type { Signature } from '@/types';

type Said = { line: string; meaning: string | null; careful: boolean };

const WHO = 'Recordant doesn’t check who signed. Open the file in a PDF reader to see that.';

/**
 * What to say about a PDF's digital signature (W2.11, D-159; W14.9, D-227):
 * that one is there, and whether the file is as it was signed. Never that it
 * is valid, which would say who signed.
 */
const SAID: Record<NonNullable<Signature>, Said> = {
    intact: { line: 'Digital signature intact', meaning: `The file has not changed since it was last signed. ${WHO}`, careful: false },
    added_to: { line: 'Added to after signing', meaning: `What was signed has not changed, but something was added to the file after the last signature. ${WHO}`, careful: true },
    changed: { line: 'Digital signature not intact', meaning: 'The file was changed after it was signed, before it was sent here. Ask whoever sent it for the signed file.', careful: true },
    unclear: { line: 'Digital signature could not be checked', meaning: 'The file contains a digital signature, but Recordant can’t tell whether it is intact. Open the file in a PDF reader to see that.', careful: true },
    signed: { line: 'Contains a digital signature', meaning: null, careful: false },
    not_checked: { line: 'Not checked for a digital signature', meaning: null, careful: false },
};

export function signatureSaid(signature: NonNullable<Signature>): Said {
    return SAID[signature];
}
