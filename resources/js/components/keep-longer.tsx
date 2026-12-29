// Keeping one Document longer than its type says (W11.1, D-236), from its own
// page or from the list of what is past its retention.
import { useForm } from '@inertiajs/react';
import { type FormEvent, useId, useRef } from 'react';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { FormButtons } from '@/components/version-actions';

export function KeepLongerForm({ document, now, onClose }: { document: string; now?: { until: string; reason: string } | null; onClose: () => void }) {
    const id = useId();
    const element = useRef<HTMLFormElement>(null);
    const refused = useFirstWrong(element);
    const form = useForm({ until: now?.until ?? '', reason: now?.reason ?? '' });
    const { data, errors, setData } = form;

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/documents/${document}/keep-longer`, { preserveScroll: true, onSuccess: onClose, onError: refused });
    }

    return (
        <form ref={element} onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <Field id={`${id}-until`} label="Keep until" error={errors.until}>
                <Input id={`${id}-until`} type="date" max="2100-12-31" className="w-fit" value={data.until} {...wrong(`${id}-until`, errors.until)} onChange={(e) => setData('until', e.target.value)} />
            </Field>
            <Field id={`${id}-reason`} label="Reason" error={errors.reason} hint="Everyone who can open the Document reads it.">
                <Textarea id={`${id}-reason`} rows={3} maxLength={1000} value={data.reason} {...wrong(`${id}-reason`, errors.reason, true)} onChange={(e) => setData('reason', e.target.value)} />
            </Field>
            <FormButtons busy={form.processing} submitLabel="Keep longer" busyLabel="Saving…" onClose={onClose} />
        </form>
    );
}
