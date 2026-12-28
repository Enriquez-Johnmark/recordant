// Who approves the Versions of a Document type, and in which order (W10.1,
// D-233), on the Document types page: the steps, and the form that changes
// all of them at once.
import { useForm } from '@inertiajs/react';
import { Plus, X } from 'lucide-react';
import { type FormEvent, useCallback, useId, useRef } from 'react';
import { FieldError } from '@/components/field-error';
import { InPlace, useOneOpen } from '@/components/in-place';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Select, SelectContent, SelectGroup, SelectItem, SelectLabel, SelectTrigger, SelectValue } from '@/components/ui/select';
import { FormButtons } from '@/components/version-actions';
import { type Approvers, type ApprovalStep, MOST_STEPS, stepKind } from '@/lib/document-types';
import type { DocumentType } from '@/types';

export function ApprovalSteps({ type, steps, approvers }: { type: DocumentType; steps: ApprovalStep[]; approvers: Approvers }) {
    const title = useRef<HTMLHeadingElement>(null);
    const { open, toggle, close } = useOneOpen<string>(useCallback(() => title.current, []));

    return (
        <section aria-labelledby="approval-title" className="border-t p-5 sm:p-6">
            <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                    <h3 id="approval-title" ref={title} tabIndex={-1} className="text-base font-semibold outline-none">Approval</h3>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        Who approves a Version before it can be Official, one after the other. A step counts only for someone who contributes to the Document’s Folder; it opens nothing to anyone.
                    </p>
                </div>
                {open !== 'edit' && <Button variant="outline" size="sm" aria-expanded={false} onClick={() => toggle('edit')}>{steps.length === 0 ? 'Set up approval' : 'Edit approval steps'}</Button>}
            </div>
            {open === 'edit' ? (
                <InPlace as="h4" title={`Approval steps of ${type.name}`} hint="Versions that wait for approval now keep the steps they were asked with. What is Official stays so." onClose={close}>
                    <StepsForm url={`/document-types/${type.id}/steps`} steps={steps} approvers={approvers} onClose={close} />
                </InPlace>
            ) : steps.length === 0 ? (
                <p className="mt-4 rounded-md border border-dashed px-4 py-3 text-sm text-muted-foreground">No approval is needed. Whoever manages the Folder marks a Version Official.</p>
            ) : (
                <ol className="mt-4 divide-y rounded-lg border">
                    {steps.map((step, index) => (
                        <li key={index} className="flex flex-wrap items-center gap-x-3 gap-y-1 px-4 py-3 text-sm">
                            <span className="text-muted-foreground tabular-nums">{index + 1}</span>
                            <span className="min-w-0 font-medium break-words">{step.name}</span>
                            <span className="text-muted-foreground">{stepKind(step.who)}</span>
                            {step.gone && <StatusLabel tone="warn">Works here no more</StatusLabel>}
                        </li>
                    ))}
                </ol>
            )}
        </section>
    );
}

function StepsForm({ url, steps, approvers, onClose }: { url: string; steps: ApprovalStep[]; approvers: Approvers; onClose: () => void }) {
    const id = useId();
    const form = useForm({ steps: steps.length > 0 ? steps.map((step) => (step.gone ? '' : step.who)) : [''] });
    const list = form.data.steps;
    const set = (index: number, who: string) => form.setData('steps', list.map((one, i) => (i === index ? who : one)));
    const errors = form.errors as Record<string, string | undefined>;
    const add = useRef<HTMLButtonElement>(null);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(url, { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            {list.length === 0 && <p className="text-sm">No steps: a Version needs no approval.</p>}
            <ol className="grid gap-3">
                {list.map((who, index) => (
                    <li key={index} className="flex items-center gap-2">
                        <label htmlFor={`${id}-${index}`} className="w-14 shrink-0 text-sm font-medium">Step {index + 1}</label>
                        <Select value={who} onValueChange={(value) => set(index, value)}>
                            <SelectTrigger id={`${id}-${index}`} className="w-full min-w-0" aria-describedby={`${id}-problem`} aria-invalid={!!errors.steps || undefined}><SelectValue placeholder="Choose a role or a person" /></SelectTrigger>
                            <SelectContent>
                                <SelectGroup>
                                    <SelectLabel>Roles</SelectLabel>
                                    {approvers.roles.map((one) => <SelectItem key={one.who} value={one.who}>{one.name}</SelectItem>)}
                                </SelectGroup>
                                <SelectGroup>
                                    <SelectLabel>People</SelectLabel>
                                    {approvers.people.map((one) => <SelectItem key={one.who} value={one.who}>{one.name}{one.email && ` (${one.email})`}</SelectItem>)}
                                </SelectGroup>
                            </SelectContent>
                        </Select>
                        <Button type="button" variant="ghost" size="icon" aria-label={`Remove step ${index + 1}`} onClick={() => {
                            form.setData('steps', list.filter((_, i) => i !== index));
                            add.current?.focus();
                        }}><X aria-hidden /></Button>
                    </li>
                ))}
            </ol>
            <div id={`${id}-problem`}><FieldError message={errors.steps} /></div>
            <Button ref={add} type="button" variant="outline" size="sm" className="justify-self-start" disabled={list.length >= MOST_STEPS} onClick={() => form.setData('steps', [...list, ''])}><Plus aria-hidden /> Add step</Button>
            <FormButtons busy={form.processing} disabled={list.includes('')} submitLabel="Save steps" busyLabel="Saving…" onClose={onClose} />
        </form>
    );
}
