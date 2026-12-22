// Choosing a Contact by part of its name (W6.2, D-164): a text box with the
// browser's own list, as the Document type picker has, filled from the
// server as the person types. Clearing the box chooses none. What is typed
// and is no Contact is given on as it is, so the server refuses it instead
// of it being lost.
import { useEffect, useId, useState } from 'react';
import { wrong } from '@/components/form-field';
import { Input } from '@/components/ui/input';
import { companyHeaders } from '@/lib/company';
import { choicesOf, chosenFrom, type FoundContact } from '@/lib/projects';

type Props = {
    id: string;
    /** The one chosen when the form opened: '' for none. */
    contact: string;
    name: string;
    error: string | undefined;
    onChange: (contact: string) => void;
};

/** How long typing pauses before the server is asked. */
const PAUSE = 200;

export function ContactPicker({ id, contact, name, error, onChange }: Props) {
    const [text, setText] = useState(name);
    /** What the server found; none while nobody has typed, false when it could not be asked. */
    const [found, setFound] = useState<FoundContact[] | false | null>(null);
    const [chosen, setChosen] = useState(contact);
    const list = useId();
    const asked = chosen === '' ? text.trim() : '';

    useEffect(() => {
        if (asked === '') return undefined;
        const left = new AbortController();
        const timer = setTimeout(async () => {
            try {
                const response = await fetch(`/contacts/find?${new URLSearchParams({ q: asked })}`, {
                    headers: { Accept: 'application/json', ...companyHeaders() },
                    signal: left.signal,
                });
                setFound(response.ok && await response.json() as FoundContact[]);
            } catch {
                if (!left.signal.aborted) setFound(false);
            }
        }, PAUSE);
        return () => {
            clearTimeout(timer);
            left.abort();
        };
    }, [asked]);

    const choices = choicesOf(found || []);

    function type(next: string) {
        const one = chosenFrom(choices, next)?.id ?? '';
        setText(next);
        setChosen(one);
        onChange(one || next.trim());
    }

    /** Typed in full before the list came: choose it on leaving the box. */
    function leave() {
        if (asked !== '') type(chosenFrom(choices, text)?.value ?? text);
    }

    const none = !error && asked !== '' && found !== null && (found === false || choices.length === 0);

    return (
        <div>
            <Input id={id} list={list} autoComplete="off" maxLength={200} value={text} {...wrong(id, error, true)} onChange={(e) => type(e.target.value)} onBlur={leave} />
            <datalist id={list}>{choices.map((choice) => <option key={choice.id} value={choice.value}>{choice.value}</option>)}</datalist>
            <output aria-live="polite" className="block text-xs text-muted-foreground not-empty:mt-1.5">
                {none && (found === false ? 'The Contacts could not be looked up. Check your connection and type again.' : 'No Contact has this in its name. Add it on the Contacts page first, or leave this empty.')}
            </output>
        </div>
    );
}
