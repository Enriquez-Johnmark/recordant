// Choosing a Contact or a Project by part of its name (W6.2, D-164; W6.3): a
// text box with the browser's own list, as the Document type picker has,
// filled from the server as the person types. Clearing the box chooses none.
// What is typed and is on no list is given on as it is, so the server refuses
// it instead of it being lost.
import { useEffect, useEffectEvent, useId, useState } from 'react';
import { wrong } from '@/components/form-field';
import { Input } from '@/components/ui/input';
import { companyHeaders } from '@/lib/company';
import { type ContactChoice, chosenFrom } from '@/lib/projects';

type Props<Found> = {
    id: string;
    /** The one chosen when the form opened: '' for none. */
    chosen: string;
    name: string;
    error: string | undefined;
    /** Where to ask, with what was typed as `q`. */
    from: string;
    /** What the list offers for what was found. */
    offer: (found: readonly Found[]) => ContactChoice[];
    /** Said when nothing has what was typed, and when the server could not be asked. */
    none: string;
    failed: string;
    onChange: (chosen: string) => void;
};

/** How long typing pauses before the server is asked. */
const PAUSE = 200;

export function RecordPicker<Found>({ id, chosen: before, name, error, from, offer, none, failed, onChange }: Props<Found>) {
    const [text, setText] = useState(name);
    /** What the server found; none while nobody has typed, false when it could not be asked. */
    const [found, setFound] = useState<Found[] | false | null>(null);
    const [chosen, setChosen] = useState(before);
    const list = useId();
    const asked = chosen === '' ? text.trim() : '';

    /** The list came: a name typed in full is chosen, also when the person has left the box since. */
    const arrived = useEffectEvent((now: Found[] | false) => {
        setFound(now);
        const one = chosenFrom(offer(now || []), asked);
        if (!one) return;
        setChosen(one.id);
        onChange(one.id);
    });

    useEffect(() => {
        if (asked === '') return undefined;
        const left = new AbortController();
        const timer = setTimeout(async () => {
            try {
                const response = await fetch(`${from}?${new URLSearchParams({ q: asked })}`, {
                    headers: { Accept: 'application/json', ...companyHeaders() },
                    signal: left.signal,
                });
                arrived(response.ok && await response.json() as Found[]);
            } catch {
                if (!left.signal.aborted) setFound(false);
            }
        }, PAUSE);
        return () => {
            clearTimeout(timer);
            left.abort();
        };
    }, [asked, from]);

    const choices = offer(found || []);

    function type(next: string) {
        const one = chosenFrom(choices, next)?.id ?? '';
        setText(next);
        setChosen(one);
        onChange(one || next.trim());
    }

    const nothing = !error && asked !== '' && found !== null && (found === false || choices.length === 0);

    return (
        <div>
            <Input id={id} list={list} autoComplete="off" maxLength={200} value={text} {...wrong(id, error, true)} onChange={(e) => type(e.target.value)} />
            <datalist id={list}>{choices.map((choice) => <option key={choice.id} value={choice.value}>{choice.value}</option>)}</datalist>
            <output aria-live="polite" className="block text-xs text-muted-foreground not-empty:mt-1.5">
                {nothing && (found === false ? failed : none)}
            </output>
        </div>
    );
}
