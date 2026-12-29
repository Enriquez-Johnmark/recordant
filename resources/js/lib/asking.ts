// A page that asks the server again and again for what is on its way, such as
// a preview (W3.6). While it is being left it neither starts nor keeps a
// request: WebKit calls one that is broken off an error. Starting a download
// looks the same to a page that stays, so nothing but this may be stopped
// then: the next time it asks makes up for it.
// oxlint-disable-next-line no-restricted-imports -- the one place that asks.
import { usePoll } from '@inertiajs/react';

const PAUSE = 5000;
const underWay = new Set<() => void>();
let leaving = false;

export function stopAskingWhenLeft(): void {
    window.addEventListener('beforeunload', () => {
        leaving = true;
        setTimeout(() => { leaving = false; }, PAUSE);
        for (const cancel of underWay) cancel();
    });
}

/** Asks for `only` every so many milliseconds, once it is started. */
export function useAsking(every: number, only: string[], options: { autoStart: boolean } = { autoStart: false }) {
    return usePoll(every, () => {
        let cancel = () => {};
        return {
            only,
            onBefore: () => !leaving,
            onCancelToken: (token) => {
                cancel = token.cancel;
                underWay.add(cancel);
            },
            onFinish: () => { underWay.delete(cancel); },
        };
    }, options);
}
