// How long the Documents of a type are kept (W11.1, D-236), on the Document
// types page. We suggest no period of our own: what says so has to be typed.
import { router, useForm } from '@inertiajs/react';
import { type FormEvent, useCallback, useId, useRef, useState } from 'react';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { InPlace, useOneOpen } from '@/components/in-place';
import { useProjectWord } from '@/components/project-parts';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { FormButtons } from '@/components/version-actions';
import { countFrom, type Rule, ruleLine } from '@/lib/retention';
import type { DocumentType } from '@/types';

export function TypeRetention({ type, rule }: { type: DocumentType; rule: Rule | null }) {
    const { one } = useProjectWord();
    const title = useRef<HTMLHeadingElement>(null);
    const { open, toggle, close } = useOneOpen<string>(useCallback(() => title.current, []));
    const [busy, setBusy] = useState(false);
    const [failed, setFailed] = useState(false);
    const url = `/document-types/${type.id}/retention`;

    const remove = () => router.delete(url, {
        preserveScroll: true,
        onStart: () => { setBusy(true); setFailed(false); },
        onFinish: () => setBusy(false),
        onSuccess: () => title.current?.focus(),
        onError: () => setFailed(true),
    });

    return (
        <section aria-labelledby="retention-title" className="border-t p-5 sm:p-6">
            <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0 basis-72 grow">
                    <h3 id="retention-title" ref={title} tabIndex={-1} className="text-base font-semibold outline-none">Retention</h3>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        How long its Documents have to be kept. Nothing is ever deleted by itself: admins see what is past it, beside Trash.
                    </p>
                </div>
                {open !== 'edit' && (
                    <div className="flex gap-2">
                        <Button variant="outline" size="sm" aria-expanded={false} onClick={() => toggle('edit')}>{rule ? 'Edit retention' : 'Set retention'}</Button>
                        {rule && <Button variant="ghost" size="sm" disabled={busy} onClick={remove}>{busy ? 'Removing…' : 'Remove retention'}</Button>}
                    </div>
                )}
            </div>
            {failed && <p role="alert" className="mt-3 text-sm text-destructive">The rule was not removed. Try again.</p>}
            {open === 'edit' ? (
                <InPlace as="h4" title={`Retention of ${type.name}`} hint="It counts for Documents filed already too. Recordant suggests no period yet, so ask your lawyer or tax adviser." onClose={close}>
                    <RuleForm url={url} rule={rule} onClose={close} />
                </InPlace>
            ) : rule ? (
                <div className="mt-4 rounded-lg border px-4 py-3 text-sm">
                    <p className="font-medium">{ruleLine(rule, one)}</p>
                    <p className="mt-0.5 break-words text-muted-foreground">{rule.source}</p>
                </div>
            ) : (
                <p className="mt-4 rounded-md border border-dashed px-4 py-3 text-sm text-muted-foreground">No rule: its Documents are kept until someone deletes them. Recordant suggests no period yet.</p>
            )}
        </section>
    );
}

function RuleForm({ url, rule, onClose }: { url: string; rule: Rule | null; onClose: () => void }) {
    const id = useId();
    const { one } = useProjectWord();
    const element = useRef<HTMLFormElement>(null);
    const refused = useFirstWrong(element);
    const form = useForm({ years: rule ? String(rule.years) : '', from: (rule?.from ?? '') as string, source: rule?.source ?? '' });
    const { data, errors, setData } = form;

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((typed) => ({ ...typed, from: typed.from === '' ? null : typed.from }));
        form.post(url, { preserveScroll: true, onSuccess: onClose, onError: refused });
    }

    return (
        <form ref={element} onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <Field id={`${id}-years`} label="Years to keep" error={errors.years}>
                <Input id={`${id}-years`} inputMode="numeric" autoComplete="off" maxLength={3} className="w-24" value={data.years} {...wrong(`${id}-years`, errors.years)} onChange={(e) => setData('years', e.target.value)} />
            </Field>
            <Field id={`${id}-from`} label="Counted from" error={errors.from} hint={data.from === 'project_closed' ? `Every ${one} a Document is linked to must be closed with an end date. The last one counts.` : undefined}>
                <Select value={data.from} onValueChange={(value) => setData('from', value)}>
                    <SelectTrigger id={`${id}-from`} className="w-full" {...wrong(`${id}-from`, errors.from, data.from === 'project_closed')}><SelectValue placeholder="Choose a day" /></SelectTrigger>
                    <SelectContent>{countFrom(one).map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
                </Select>
            </Field>
            <Field id={`${id}-source`} label="What requires it" error={errors.source} hint="A law, a contract, or your adviser’s letter with its date. Everyone who can open a Document reads it.">
                <Input id={`${id}-source`} autoComplete="off" maxLength={500} value={data.source} {...wrong(`${id}-source`, errors.source, true)} onChange={(e) => setData('source', e.target.value)} />
            </Field>
            <FormButtons busy={form.processing} submitLabel="Save retention" busyLabel="Saving…" onClose={onClose} />
        </form>
    );
}
