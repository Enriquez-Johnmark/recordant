// What the staff console says of Search (W4.7, D-205): counts in words, and
// whether a trigger of D-064 holds.

export type Counts = { searches: number; found_nothing: number; over_500_ms: number; over_1500_ms: number };

export type Trigger = 'holds' | 'does_not' | 'too_early';

export type Watched = {
    last_week: Counts;
    week_before: Counts;
    text_bytes: number | null;
    slow: Trigger;
    nothing: Trigger;
    text: Trigger;
    days: ({ day: string } & Counts)[];
    companies: ({ id: string; name: string; text_bytes: number | null } & Counts)[];
};

/** A part of some searches in hundredths: never "0%" of one that is there. */
export function share(part: number, all: number) {
    if (all === 0) return '–';
    if (part === 0) return '0%';
    const hundredths = Math.round((part / all) * 100);
    if (hundredths === 0) return 'under 1%';
    // Nor all of them when one is not.
    if (hundredths === 100 && part < all) return 'over 99%';
    return `${hundredths}%`;
}

export function triggerLabel(trigger: Trigger): { tone: 'ok' | 'warn' | 'neutral'; text: string } {
    if (trigger === 'holds') return { tone: 'warn', text: 'Over' };
    return trigger === 'too_early' ? { tone: 'neutral', text: 'Too early' } : { tone: 'ok', text: 'Within' };
}

/** What is to be done, in one sentence. */
export function verdict({ slow, nothing, text }: Pick<Watched, 'slow' | 'nothing' | 'text'>) {
    if ([slow, nothing, text].includes('holds')) return 'A limit has been passed: decide whether Search needs an engine of its own (D-064).';
    if (slow === 'too_early' || nothing === 'too_early') return 'Too few searches so far to say how Search does.';
    return 'PostgreSQL does well enough: no limit has been passed.';
}
