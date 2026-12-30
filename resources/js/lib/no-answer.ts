// What is said when Recordant gives no answer of its own: the connection is
// gone, or something in front of it answered instead. Without this a Save
// does nothing and says nothing, and the framework shows the raw answer in a
// box over the page. What someone typed stays in either case.
import { router } from '@inertiajs/react';
import { toast } from 'sonner';

/** One message at a time: a second try takes the place of the first. */
const ID = 'no-answer';

export function unreachable(): string {
    return 'Recordant can’t be reached. Check your connection, then try again.';
}

export function unanswered(status: number): string {
    return status === 413
        ? 'That is too much to send at once. Send less, or in parts.'
        : 'That didn’t work. Try again in a moment.';
}

/** Recordant's own pages have this header, those that say no as well. */
export const isOurAnswer = (headers: Record<string, unknown>): boolean => headers['x-inertia'] !== undefined;

export function sayWhenUnanswered(): void {
    router.on('networkError', () => {
        toast.error(unreachable(), { id: ID });
        return false;
    });
    router.on('httpException', ({ detail: { response } }) => {
        if (isOurAnswer(response.headers)) return;
        toast.error(unanswered(response.status), { id: ID });
        return false;
    });
}
