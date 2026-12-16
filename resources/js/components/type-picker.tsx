import { useId, useState } from 'react';
import { Input } from '@/components/ui/input';
import { aliasLabel, resolveType } from '@/lib/document-types';
import type { DocumentType } from '@/types';

/**
 * The filing panel's Document type picker (W2.3, D-153): a text box with
 * the browser's own list of the company's types, so typing part of a name
 * or an alias narrows it ("OR" shows Payment Receipt). Typing a name or an
 * alias in full chooses that type.
 */
export function TypePicker({
    id,
    types,
    value,
    onChange,
    invalid,
}: {
    id: string;
    types: DocumentType[];
    value: string;
    onChange: (typeId: string) => void;
    invalid?: boolean;
}) {
    const chosen = types.find((t) => t.id === value) ?? null;
    const [text, setText] = useState(chosen?.name ?? '');
    const listId = useId();
    const hintId = useId();
    const unknown = text.trim() !== '' && resolveType(types, text) === null;

    function type(next: string) {
        setText(next);
        onChange(resolveType(types, next)?.id ?? '');
    }

    return (
        <>
            <Input
                id={id}
                list={listId}
                autoComplete="off"
                placeholder="Type a name or alias, e.g. OR or 2307"
                value={text}
                aria-invalid={invalid || undefined}
                aria-describedby={unknown ? hintId : undefined}
                onChange={(e) => type(e.target.value)}
                // A chosen alias reads back as the type's own name.
                onBlur={() => {
                    const found = resolveType(types, text);
                    if (found) {
                        setText(found.name);
                    }
                }}
            />
            <datalist id={listId}>
                {types.map((t) => <option key={t.id} value={t.name}>{aliasLabel(t) || t.name}</option>)}
            </datalist>
            {unknown && (
                <p id={hintId} className="text-xs text-muted-foreground">
                    Choose a type from the list. An admin can add one on the Document types page.
                </p>
            )}
        </>
    );
}
