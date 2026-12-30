// An Activity log entry in words (src/activity_words.rs), as a Document's page
// (W2.13, D-158) and the Activity page (W5.4, D-162) both show it: who did
// what, the values that changed, then the notes.
import type { Changed, Told } from '@/lib/document-page';
import { formatDate, formatTime } from '@/lib/format';

export function EntryWords({ told: { who, did, notes, changes } }: { told: Told }) {
    return (
        <>
            <p className="wrap-anywhere">{who !== null && <span className="font-medium">{who} </span>}{did}</p>
            {changes.length > 0 && (
                <ul className="mt-1 grid gap-0.5">
                    {changes.map((change, index) => <Change key={`${index} ${change.label}`} change={change} />)}
                </ul>
            )}
            {notes.map((note) => <p key={note} className="mt-1 wrap-anywhere whitespace-pre-line">{note}</p>)}
        </>
    );
}

/** "Dec 22, 2026, 03:04 PM", in Manila. */
export function EntryTime({ at }: { at: string }) {
    return <time dateTime={at}>{formatDate(at)}, {formatTime(at).split(', ').at(-1)}</time>;
}

function Change({ change: { label, from, to } }: { change: Changed }) {
    if (from === null) return <li className="wrap-anywhere">{label}: added {to}</li>;
    if (to === null) return <li className="wrap-anywhere">{label}: removed {from}</li>;
    return <li className="wrap-anywhere">{label}: {from} <span aria-hidden>→</span><span className="sr-only"> changed to </span> {to}</li>;
}
