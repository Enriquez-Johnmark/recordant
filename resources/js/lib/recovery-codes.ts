/** The text a person copies or downloads (W1.6): a heading, then one code a line. */
export function recoveryCodesText(codes: string[]): string {
    return ['Recordant recovery codes', 'Each code signs you in once.', '', ...codes, ''].join('\n');
}
