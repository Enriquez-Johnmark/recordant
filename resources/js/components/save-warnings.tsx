import { Button } from '@/components/ui/button';

type Props = {
    /** What the form changes: "this Contact". */
    what: string;
    alreadyThere: string | undefined;
    /** The save came from an older page. */
    stale: string | undefined;
    busy: boolean;
    onAnyway: () => void;
    onStartAgain: (() => void) | undefined;
};

/** Why a save waits for the person (W6.1, D-163): one like it is there, or someone else saved first. */
export function SaveWarnings({ what, alreadyThere, stale, busy, onAnyway, onStartAgain }: Props) {
    return (
        <>
            {alreadyThere && (
                <div role="alert" className={box}>
                    <p className="break-words">{alreadyThere} Nothing was saved yet.</p>
                    <Button type="button" variant="outline" size="sm" disabled={busy} onClick={onAnyway}>Save anyway</Button>
                </div>
            )}
            {stale && (
                <div role="alert" className={box}>
                    <p>Someone changed {what} while you were editing, so nothing was saved.</p>
                    <Button type="button" variant="outline" size="sm" onClick={onStartAgain}>Start again from what is there now</Button>
                </div>
            )}
        </>
    );
}

const box = 'grid justify-items-start gap-2 rounded-md border border-warn/25 bg-warn-soft px-4 py-3 text-sm text-warn';
