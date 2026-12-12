// Old tabs (W1.5, D-146): every request to the server names the company the
// page was drawn for, so a tab left open on another company is refused
// instead of acting in the one the person switched to.

export const COMPANY_HEADER = 'X-Recordant-Company';

let drawnFor: string | null = null;

/** Note the company the page now on screen was drawn for. */
export function drawnForPage(page: { props?: unknown }): void {
    const auth = (page.props as { auth?: { company?: { id?: unknown } | null } } | undefined)?.auth;
    const id = auth?.company?.id;
    drawnFor = typeof id === 'string' ? id : null;
}

/** The header for a request from this page: none on pages outside a company. */
export function companyHeaders(): Record<string, string> {
    return drawnFor ? { [COMPANY_HEADER]: drawnFor } : {};
}
