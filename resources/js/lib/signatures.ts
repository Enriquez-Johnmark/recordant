import type { Signature } from '@/types';

/**
 * What to say about a PDF's digital signature (W2.11, D-159). Only that one is
 * there, never that it is valid: checking a signature is W14.9's.
 */
export function signatureLine(signature: NonNullable<Signature>) {
    return signature === 'signed' ? 'Contains a digital signature' : 'Not checked for a digital signature';
}
