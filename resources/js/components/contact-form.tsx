// Adding or changing a Contact (W6.1, D-163). A name or TIN that is already
// there is a warning, with a button to save anyway: an owner and their shop
// can share a TIN. A save from an older page is refused, and says so.
import { useForm } from '@inertiajs/react';
import { Plus, X } from 'lucide-react';
import { type FormEvent, type InputHTMLAttributes, useEffect, useRef } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import { FormButtons } from '@/components/version-actions';
import { type Contact, contactForm, type ContactForm as Fields, emptyPerson, KINDS, type PersonForm } from '@/lib/contacts';

const MOST_PEOPLE = 20;

/** `contact` is none for a new one. */
export function ContactForm({ contact, onClose, onStartAgain }: { contact: Contact | null; onClose: () => void; onStartAgain?: () => void }) {
    const form = useForm<Fields>(contactForm(contact));
    const { data, setData } = form;
    // Contact persons' errors come back by their place in the list.
    const errors = form.errors as Record<string, string | undefined>;
    const element = useRef<HTMLFormElement>(null);
    const name = useRef<HTMLInputElement>(null);
    const nextKey = useRef(data.people.length);

    useEffect(() => name.current?.focus(), []);

    function send(anyway: boolean) {
        form.transform((now) => ({ ...now, anyway }));
        form.post(contact ? `/contacts/${contact.id}` : '/contacts', {
            preserveScroll: true,
            onSuccess: onClose,
            // The form is long: go to the first thing to put right.
            onError: () => requestAnimationFrame(() => element.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus()),
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send(false);
    }

    function changePerson(key: number, change: Partial<PersonForm>) {
        setData('people', data.people.map((person) => (person.key === key ? { ...person, ...change } : person)));
    }

    function addPerson() {
        const key = nextKey.current;
        nextKey.current += 1;
        setData('people', [...data.people, emptyPerson(key)]);
        requestAnimationFrame(() => document.getElementById(`person-${key}-name`)?.focus());
    }

    function removePerson(key: number) {
        setData('people', data.people.filter((person) => person.key !== key));
        form.clearErrors();
        requestAnimationFrame(() => document.getElementById('add-person')?.focus());
    }

    return (
        <form ref={element} onSubmit={submit} noValidate className="grid gap-5">
            <div className="grid max-w-2xl gap-5">
                <Field id="contact-name" label="Name" error={errors.name}>
                    <Input id="contact-name" ref={name} required maxLength={200} autoComplete="off" value={data.name} {...wrong('contact-name', errors.name)} onChange={(e) => setData('name', e.target.value)} />
                </Field>
                <div className="grid gap-5 sm:grid-cols-2">
                    <fieldset aria-describedby={errors.kind ? 'contact-kind-error' : undefined}>
                        <legend className="text-sm font-medium">Kind</legend>
                        <div className="mt-2 grid gap-2">
                            {KINDS.map(({ value, label }) => (
                                <label key={value} htmlFor={`contact-kind-${value}`} className="flex items-center gap-2 text-sm">
                                    <input type="radio" id={`contact-kind-${value}`} name="kind" value={value} checked={data.kind === value} onChange={() => setData('kind', value)} className="size-4 accent-primary" />
                                    {label}
                                </label>
                            ))}
                        </div>
                        <div id="contact-kind-error" className="mt-1.5"><FieldError message={errors.kind} /></div>
                    </fieldset>
                    <fieldset>
                        <legend className="text-sm font-medium">To your company, it is a</legend>
                        <div className="mt-2 grid gap-2">
                            {(['client', 'supplier'] as const).map((role) => (
                                <label key={role} htmlFor={`contact-${role}`} className="flex items-center gap-2 text-sm">
                                    <input type="checkbox" id={`contact-${role}`} checked={data[role]} onChange={(e) => setData(role, e.target.checked)} className="size-4 accent-primary" />
                                    {role === 'client' ? 'Client' : 'Supplier'}
                                </label>
                            ))}
                        </div>
                        <p className="mt-2 text-xs text-muted-foreground">One of these, both or neither.</p>
                    </fieldset>
                </div>
                <Field id="contact-tin" label="TIN" error={errors.tin}
                    hint={data.kind === 'person' ? 'A person’s TIN is shown only to people who can change Contacts.' : 'With or without the branch code, for example 123-456-789-000.'}>
                    <Input id="contact-tin" inputMode="numeric" autoComplete="off" maxLength={30} className="font-mono sm:max-w-64" value={data.tin} {...wrong('contact-tin', errors.tin, true)} onChange={(e) => setData('tin', e.target.value)} />
                </Field>
                <Field id="contact-address" label="Address" error={errors.address}>
                    <Textarea id="contact-address" rows={2} maxLength={500} value={data.address} {...wrong('contact-address', errors.address)} onChange={(e) => setData('address', e.target.value)} />
                </Field>
                <div className="grid gap-5 sm:grid-cols-2">
                    <Field id="contact-email" label="Email" error={errors.email}>
                        <Input id="contact-email" type="email" autoComplete="off" maxLength={255} value={data.email} {...wrong('contact-email', errors.email)} onChange={(e) => setData('email', e.target.value)} />
                    </Field>
                    <Field id="contact-phone" label="Phone" error={errors.phone}>
                        <Input id="contact-phone" type="tel" autoComplete="off" maxLength={50} value={data.phone} {...wrong('contact-phone', errors.phone)} onChange={(e) => setData('phone', e.target.value)} />
                    </Field>
                </div>
            </div>

            <fieldset className="border-t pt-4">
                <legend className="sr-only">Contact persons</legend>
                <p aria-hidden className="text-sm font-medium">Contact persons</p>
                <p className="mt-1 text-xs text-muted-foreground">Who to ask for there. You can leave this empty.</p>
                {data.people.length > 0 && (
                    <ol className="mt-3 grid gap-4">
                        {data.people.map((person, index) => (
                            <Person key={person.key} person={person} place={index + 1} errors={errors} onChange={(change) => changePerson(person.key, change)} onRemove={() => removePerson(person.key)} />
                        ))}
                    </ol>
                )}
                <FieldError message={errors.people} />
                <Button id="add-person" type="button" variant="outline" size="sm" className="mt-3" disabled={data.people.length >= MOST_PEOPLE} onClick={addPerson}>
                    <Plus aria-hidden /> Add a contact person
                </Button>
            </fieldset>

            {errors.already_there && (
                <div role="alert" className="grid justify-items-start gap-2 rounded-md border border-warn/25 bg-warn-soft px-4 py-3 text-sm text-warn">
                    <p className="break-words">{errors.already_there} Nothing was saved yet.</p>
                    <Button type="button" variant="outline" size="sm" disabled={form.processing} onClick={() => send(true)}>Save anyway</Button>
                </div>
            )}
            {errors.revision && (
                <div role="alert" className="grid justify-items-start gap-2 rounded-md border border-warn/25 bg-warn-soft px-4 py-3 text-sm text-warn">
                    <p>Someone changed this Contact while you were editing, so nothing was saved.</p>
                    <Button type="button" variant="outline" size="sm" onClick={onStartAgain}>Start again from what is there now</Button>
                </div>
            )}
            <FormButtons busy={form.processing} disabled={!!errors.revision} submitLabel={contact ? 'Save Contact' : 'Add Contact'} busyLabel="Saving…" onClose={onClose} />
        </form>
    );
}

/** What an input says of its error or hint, which `Field` shows under it. */
function wrong(id: string, error: string | undefined, hinted = false): Pick<InputHTMLAttributes<HTMLElement>, 'aria-invalid' | 'aria-describedby'> {
    return { 'aria-invalid': error ? true : undefined, 'aria-describedby': error || hinted ? `${id}-note` : undefined };
}

function Field({ id, label, hint, error, children }: { id: string; label: string; hint?: string; error: string | undefined; children: React.ReactNode }) {
    return (
        <div className="grid min-w-0 content-start gap-1.5">
            <Label htmlFor={id}>{label}</Label>
            {children}
            {(error ?? hint) && <div id={`${id}-note`}>{error ? <FieldError message={error} /> : <p className="text-xs text-muted-foreground">{hint}</p>}</div>}
        </div>
    );
}

const PERSON_FIELDS = [
    { field: 'name', label: 'Name', type: 'text', most: 200 },
    { field: 'job', label: 'Position', type: 'text', most: 100 },
    { field: 'email', label: 'Email', type: 'email', most: 255 },
    { field: 'phone', label: 'Phone', type: 'tel', most: 50 },
] as const;

function Person({ person, place, errors, onChange, onRemove }: { person: PersonForm; place: number; errors: Record<string, string | undefined>; onChange: (change: Partial<PersonForm>) => void; onRemove: () => void }) {
    return (
        <li>
            <fieldset className="grid grid-cols-[minmax(0,1fr)_auto] items-start gap-2">
                <legend className="sr-only">Contact person {place}</legend>
                <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
                    {PERSON_FIELDS.map(({ field, label, type, most }) => {
                        const id = `person-${person.key}-${field}`;
                        const error = errors[`people.${place - 1}.${field}`];
                        return (
                            <Field key={field} id={id} label={label} error={error}>
                                <Input id={id} type={type} autoComplete="off" maxLength={most} value={person[field]} {...wrong(id, error)} onChange={(e) => onChange({ [field]: e.target.value })} />
                            </Field>
                        );
                    })}
                </div>
                <Button type="button" variant="ghost" size="icon" className="mt-5" aria-label={`Remove ${person.name.trim() || `contact person ${place}`}`} onClick={onRemove}><X aria-hidden /></Button>
            </fieldset>
        </li>
    );
}
