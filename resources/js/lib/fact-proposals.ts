// The Facts AI proposes from a Document (W14.15, D-263): each waits until a
// person records it or refuses it.
import { formatDay } from './format.ts';
import { type FactKind, newFact, periodLine, type TypedFact, valueLine } from './facts.ts';
import type { LinkTo } from './links.ts';

export type FactSays = { name: string; kind: FactKind; value: string; currency?: string; unit?: string | null; from: string | null; until: string | null };

/** What recording it does to what is held already, as far as this person can read it. */
export type Effect =
    | { does: 'new' }
    | { does: 'restates' }
    | { does: 'follows'; before: FactSays[]; last: string }
    | { does: 'differs'; before: FactSays[] };

export type FactProposal = FactSays & {
    id: string;
    page: number;
    about: { to: LinkTo; id: string; name: string } | null;
    effect: Effect;
};

export type ProposedFacts = {
    proposals: FactProposal[];
    /** None when AI did not look yet. */
    state: 'waiting' | 'ready' | 'failed' | null;
    why: string | null;
    /** Whether the whole text was sent. */
    whole: boolean;
    can_ask: boolean;
};

/** A Document with Facts to look at, on the Requests page. */
export type ToCheck = { document: string; title: string; type_name: string; facts: number };

/** "PHP 50,000.00, from Jun 1, 2024". */
function held(before: readonly FactSays[]): string {
    return before.map((one) => {
        const days = periodLine(one);
        return days ? `${valueLine(one)} (${days})` : valueLine(one);
    }).join('; ');
}

/** What becomes of what it says already, or null when it says nothing. */
export function effectLine(effect: Effect): string | null {
    switch (effect.does) {
        case 'restates': return 'Recorded already. This page becomes one more source.';
        case 'follows': return `Now: ${held(effect.before)}. That ends on ${formatDay(effect.last)}.`;
        case 'differs': return `Now: ${held(effect.before)}. You say what is right.`;
        default: return null;
    }
}

/** The form starts with what is proposed. */
export function typedFrom(proposal: FactProposal, about: { to: LinkTo; id: string } | null): TypedFact {
    const { name, kind, value, currency, unit, from, until, page, effect, id } = proposal;
    return {
        ...newFact(proposal.about ?? about), name, kind, value, currency: currency ?? 'PHP', unit: unit ?? '',
        from: from ?? '', until: until ?? '', page: `${page}`, earlier: effect.does === 'follows' ? 'changed' : '', proposal: id,
    };
}

/** What the form asks from the start, because something is held already. */
export function asksAtOnce(effect: Effect): string | null {
    return effect.does === 'follows' || effect.does === 'differs' ? `It says already: ${held(effect.before)}. Say what is right.` : null;
}

/** Why AI gave nothing, and what to do. */
export function whyNoFacts(why: string | null): string {
    switch (why) {
        case 'off': return 'AI help was turned off, so nothing was sent.';
        case 'confidential': return 'It is in a Confidential folder, so nothing was sent.';
        case 'no_text': return 'No text could be read from this file, so there was nothing to send.';
        case 'limit': return 'The company used all of its AI help for this month. An admin sees how much on the AI help page.';
        case 'refused': return 'The AI would not read this one. Record its Facts yourself.';
        case 'closed':
        case 'file': return 'This file can’t be sent to AI now.';
        case 'no_reply': return 'The AI did not answer. Try again later, or record its Facts yourself.';
        default: return 'The AI gave no answer that can be used. Record its Facts yourself.';
    }
}
