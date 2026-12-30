// A page that asks the server again and again for what is on its way, such as
// a preview (W3.6). While it is being left it neither starts nor keeps a
// request: WebKit calls one that is broken off an error. Starting a download
// looks the same to a page that stays, so nothing but this may be stopped
// then: the next time it asks makes up for it.
// oxlint-disable-next-line no-restricted-imports -- the one place that asks.
import { usePage, usePoll } from '@inertiajs/react';
import type { ReloadOptions } from '@inertiajs/core';
import { isOurAnswer } from '@/lib/no-answer';
import { useCallback, useEffect, useRef } from 'react';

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

/**
 * For reading a part of the page again that nobody asked for. What the page
 * says of the last thing done stays: the server is told that this opens no page
 * (D-251), so its answer has no message, which would otherwise take the place
 * of the one that is shown.
 */
export function useQuietly(): () => Pick<ReloadOptions, 'headers' | 'preserveErrors' | 'onBeforeUpdate' | 'onNetworkError' | 'onHttpException'> {
    const { flash } = usePage();
    const said = useRef(flash);
    useEffect(() => { said.current = flash; }, [flash]);
    return useCallback(() => ({
        headers: { 'X-Asking': '1' },
        preserveErrors: true,
        // Nobody asked, so nobody is told that it did not work.
        onNetworkError: () => false,
        onHttpException: ({ headers }) => isOurAnswer(headers),
        onBeforeUpdate: (page) => {
            if (Object.keys(page.flash ?? {}).length === 0) page.flash = said.current;
        },
    }), []);
}

/** Asks for `only` every so many milliseconds, once it is started. */
export function useAsking(every: number, only: string[], options: { autoStart: boolean } = { autoStart: false }) {
    const quietly = useQuietly();
    return usePoll(every, () => {
        let cancel = () => {};
        return {
            only,
            ...quietly(),
            onBefore: () => !leaving,
            onCancelToken: (token) => {
                cancel = token.cancel;
                underWay.add(cancel);
            },
            onFinish: () => { underWay.delete(cancel); },
        };
    }, options);
}
