// Adding or changing a Project (W6.2, D-164). A code another one has is
// refused by name; the same name for the same Contact is a warning, with a
// button to save anyway. Closing suggests today as the end date.
import { useForm } from '@inertiajs/react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { ContactPicker } from '@/components/contact-picker';
import { DateDetail } from '@/components/date-detail';
import { FieldError } from '@/components/field-error';
import { Field, wrong } from '@/components/form-field';
import { useProjectWord } from '@/components/project-parts';
import { SaveWarnings } from '@/components/save-warnings';
import { Input } from '@/components/ui/input';
import { FormButtons } from '@/components/version-actions';
import { endOnClosing, type Project, projectForm, type ProjectForm as Fields, type ProjectStatus, STATUSES } from '@/lib/projects';

/** `project` is none for a new one; `today` is the day in Manila. */
export function ProjectForm({ project, today, onClose, onStartAgain }: { project: Project | null; today: string; onClose: () => void; onStartAgain?: () => void }) {
    const { one } = useProjectWord();
    const form = useForm<Fields>(projectForm(project));
    const { data, setData } = form;
    const errors = form.errors as Record<string, string | undefined>;
    const [suggested, setSuggested] = useState(false);
    const element = useRef<HTMLFormElement>(null);
    const name = useRef<HTMLInputElement>(null);

    useEffect(() => name.current?.focus(), []);

    function send(anyway: boolean) {
        form.transform((now) => ({ ...now, anyway }));
        form.post(project ? `/projects/${project.id}` : '/projects', {
            preserveScroll: true,
            onSuccess: onClose,
            onError: () => requestAnimationFrame(() => element.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus()),
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send(false);
    }

    function chooseStatus(status: ProjectStatus) {
        const ends_on = endOnClosing(data, status, today, suggested);
        setSuggested(status === 'closed' && (suggested || ends_on !== data.ends_on));
        setData({ ...data, status, ends_on });
    }

    return (
        <form ref={element} onSubmit={submit} noValidate className="grid gap-5">
            <div className="grid max-w-2xl gap-5">
                <Field id="project-name" label="Name" hint="Everyone in the company can see this name." error={errors.name}>
                    <Input id="project-name" ref={name} required maxLength={200} autoComplete="off" value={data.name} {...wrong('project-name', errors.name, true)} onChange={(e) => setData('name', e.target.value)} />
                </Field>
                <div className="grid gap-5 sm:grid-cols-2">
                    <Field id="project-code" label="Code" hint="Your own number for it, for example 2026-014. You can leave this empty." error={errors.code}>
                        <Input id="project-code" maxLength={40} autoComplete="off" value={data.code} {...wrong('project-code', errors.code, true)} onChange={(e) => setData('code', e.target.value)} />
                    </Field>
                    <Field id="project-contact" label="Main Contact" hint="Type part of the name. You can leave this empty." error={errors.contact}>
                        <ContactPicker id="project-contact" contact={project?.contact_id ?? ''} name={project?.contact ?? ''} error={errors.contact} onChange={(contact) => setData('contact', contact)} />
                    </Field>
                </div>
                <fieldset aria-describedby={errors.status ? 'project-status-error' : undefined}>
                    <legend className="text-sm font-medium">Status</legend>
                    <div className="mt-2 flex flex-wrap gap-x-6 gap-y-2">
                        {STATUSES.map(({ value, label }) => (
                            <label key={value} htmlFor={`project-status-${value}`} className="flex items-center gap-2 text-sm">
                                <input type="radio" id={`project-status-${value}`} name="status" value={value} checked={data.status === value} onChange={() => chooseStatus(value)} className="size-4 accent-primary" />
                                {label}
                            </label>
                        ))}
                    </div>
                    <div id="project-status-error" className="mt-1.5"><FieldError message={errors.status} /></div>
                </fieldset>
                <div className="grid gap-5 sm:grid-cols-2">
                    <DateDetail id="project-starts" label="Start date" value={data.starts_on} error={errors.starts_on} onChange={(value) => setData('starts_on', value)} />
                    <DateDetail id="project-ends" label="End date" hint={suggested ? 'Today, because it is being closed. Change it if it ended another day.' : undefined} value={data.ends_on} error={errors.ends_on}
                        onChange={(value) => {
                            setSuggested(false);
                            setData('ends_on', value);
                        }} />
                </div>
            </div>

            <SaveWarnings what={project ? `“${project.name}”` : 'it'} alreadyThere={errors.already_there} stale={errors.revision} busy={form.processing} onAnyway={() => send(true)} onStartAgain={onStartAgain} />
            <FormButtons busy={form.processing} disabled={!!errors.revision} submitLabel={project ? `Save ${one}` : `Add ${one}`} busyLabel="Saving…" onClose={onClose} />
        </form>
    );
}
