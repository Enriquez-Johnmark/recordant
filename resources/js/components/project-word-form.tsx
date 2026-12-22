// What the company calls its Projects (W6.2, D-164), chosen by an admin:
// one of the usual words, or its own for one and for many.
import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { Field, wrong } from '@/components/form-field';
import { useProjectWord } from '@/components/project-parts';
import { Input } from '@/components/ui/input';
import { FormButtons } from '@/components/version-actions';
import { WORDS } from '@/lib/projects';

const OWN = 'own';

export function ProjectWordForm({ onClose }: { onClose: () => void }) {
    const now = useProjectWord();
    const usual = WORDS.some(({ one, many }) => one === now.one && many === now.many);
    const form = useForm({ choice: usual ? now.one : OWN, one: usual ? '' : now.one, many: usual ? '' : now.many });
    const { data, setData, errors } = form;

    function submit(event: FormEvent) {
        event.preventDefault();
        const chosen = WORDS.find(({ one }) => one === data.choice);
        form.transform(({ one, many }) => ({ ...(chosen ?? { one, many }) }));
        form.post('/projects/word', { preserveScroll: true, onSuccess: onClose });
    }

    const radio = (value: string, label: string) => (
        <label key={value} htmlFor={`word-${value}`} className="flex items-center gap-2 text-sm">
            <input type="radio" id={`word-${value}`} name="word" value={value} checked={data.choice === value} onChange={() => setData('choice', value)} className="size-4 accent-primary" />
            {label}
        </label>
    );

    return (
        <form onSubmit={submit} noValidate className="grid gap-5">
            <fieldset>
                <legend className="text-sm font-medium">The word</legend>
                <div className="mt-2 grid max-w-2xl grid-cols-2 gap-x-6 gap-y-2 sm:grid-cols-3">
                    {WORDS.map(({ one, many }) => radio(one, many))}
                    {radio(OWN, 'Your own word')}
                </div>
            </fieldset>
            {data.choice === OWN && (
                <div className="grid max-w-2xl gap-5 sm:grid-cols-2">
                    <Field id="word-one" label="For one" hint="For example, Matter." error={errors.one}>
                        <Input id="word-one" maxLength={30} autoComplete="off" value={data.one} {...wrong('word-one', errors.one, true)} onChange={(e) => setData('one', e.target.value)} />
                    </Field>
                    <Field id="word-many" label="For more than one" hint="For example, Matters." error={errors.many}>
                        <Input id="word-many" maxLength={30} autoComplete="off" value={data.many} {...wrong('word-many', errors.many, true)} onChange={(e) => setData('many', e.target.value)} />
                    </Field>
                </div>
            )}
            <FormButtons busy={form.processing} submitLabel="Save word" busyLabel="Saving…" onClose={onClose} />
        </form>
    );
}
