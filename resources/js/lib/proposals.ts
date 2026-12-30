// What AI proposes for an item in the Inbox (W14.2, D-262). A person takes
// each one into the form, and nothing is saved before the form is.

export type Read<T> = { value: T; page: number };

export type Proposed = {
    document_date: Read<string> | null;
    amount: Read<{ amount: string; currency: string }> | null;
    reference: Read<string> | null;
    supplier: Read<string> | null;
    /** The digits of the supplier's TIN. */
    tin: Read<string> | null;
};

export type Reading = {
    state: 'can_ask' | 'waiting' | 'ready' | 'failed';
    /** Why there is nothing, when it failed. */
    why: string | null;
    found: Proposed | null;
    /** Whether the whole text was sent. */
    whole: boolean;
    /** The one Contact that has the supplier's TIN or name. */
    contact: { id: string; name: string } | null;
};

/** Whether AI found none of what it was asked for. */
export function foundNothing(found: Proposed): boolean {
    return Object.values(found).every((one) => one === null);
}

/** Why AI gave nothing, and what to do. */
export function whyNothing(why: string | null): string {
    switch (why) {
        case 'off': return 'AI help was turned off, so nothing was sent.';
        case 'confidential': return 'It is in a Confidential folder, so nothing was sent.';
        case 'no_text': return 'No text was read from this file yet, so there was nothing to send.';
        case 'limit': return 'The company used all of its AI help for this month. An admin sees how much on the AI help page.';
        case 'refused': return 'The AI would not read this one. Fill in the details yourself.';
        case 'closed':
        case 'file': return 'This file can’t be sent to AI now.';
        case 'no_reply': return 'The AI did not answer. Try again later, or fill in the details yourself.';
        default: return 'The AI gave no answer that can be used. Fill in the details yourself.';
    }
}
