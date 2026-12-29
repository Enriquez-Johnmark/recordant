// Who outside the company can open a Folder in the client portal (W12.2,
// D-250), on its Access tab.
import { router, useForm } from '@inertiajs/react';
import { Globe } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Field, wrong } from '@/components/form-field';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import type { OutsideAccess } from '@/lib/portal';

const MAY = [
    { value: 'look', label: 'Look' },
    { value: 'download', label: 'Look and download' },
] as const;

/** `editable`: the Folder has the list itself, and is not Confidential. */
export function OutsideList({ folder, access, editable }: { folder: string; access: OutsideAccess; editable: boolean }) {
    return (
        <section aria-labelledby="outside-title" className="mt-6 border-t pt-5">
            <h4 id="outside-title" className="text-sm font-semibold">People outside the company</h4>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                {access.open_to.length === 0 ? 'Nobody outside can open it. ' : ''}In the client portal they see only Official Versions, here and in the Folders inside that follow this list.
            </p>
            {access.open_to.length > 0 && (
                <ul aria-labelledby="outside-title" className="mt-4 divide-y rounded-lg border">
                    {access.open_to.map((person) => <Row key={person.id} folder={folder} person={person} editable={editable} />)}
                </ul>
            )}
            {editable && access.people.length > 0 && <Open folder={folder} people={access.people} />}
        </section>
    );
}

function Row({ folder, person, editable }: { folder: string; person: OutsideAccess['open_to'][number]; editable: boolean }) {
    const { id, name, email, downloads, invited } = person;
    const [confirming, setConfirming] = useState(false);
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const reentry = useReentry();
    const may = downloads ? 'download' : 'look';

    function change(next: string) {
        setBusy(true);
        setProblem(null);
        router.post(`/folders/${folder}/outside`, { person: id, may: next }, {
            preserveScroll: true,
            onError: (errors) => reentry.askIfNeeded(errors, () => change(next)) || setProblem(errors.person ?? errors.may ?? null),
            onFinish: () => setBusy(false),
        });
    }

    return (
        <li className="grid gap-3 px-4 py-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center">
            <div className="flex min-w-0 items-start gap-3">
                <Globe className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden />
                <div className="min-w-0">
                    <div className="text-sm font-medium break-words">{name}</div>
                    <div className="text-xs text-muted-foreground"><span className="break-all">{email}</span>{invited && ' · Has not accepted the invitation yet'}</div>
                </div>
            </div>
            {!editable ? (
                <span className="text-sm sm:text-right">{MAY.find(({ value }) => value === may)?.label}</span>
            ) : confirming ? (
                <fieldset className="grid gap-2 sm:justify-items-end">
                    <legend className="sr-only">Close this Folder to {name}?</legend>
                    <div className="flex gap-2">
                        <Button variant="outline" size="sm" disabled={busy} onClick={() => router.delete(`/folders/${folder}/outside/${id}`, { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false) })}>{busy ? 'Closing…' : 'Close it to them'}</Button>
                        <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirming(false)}>Keep it</Button>
                    </div>
                </fieldset>
            ) : (
                <div className="flex items-center gap-2">
                    <Select value={may} onValueChange={change} disabled={busy}>
                        <SelectTrigger size="sm" className="w-48" aria-label={`What ${name} may do`}><SelectValue /></SelectTrigger>
                        <SelectContent>{MAY.map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
                    </Select>
                    <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirming(true)}>Close<span className="sr-only"> to {name}</span></Button>
                </div>
            )}
            {problem && <div className="sm:col-span-2"><FieldError message={problem} /></div>}
            {reentry.dialog}
        </li>
    );
}

function Open({ folder, people }: { folder: string; people: OutsideAccess['people'] }) {
    const form = useForm({ person: '', may: 'look' });
    const { data, setData, errors } = form;
    const reentry = useReentry();

    function send() {
        form.post(`/folders/${folder}/outside`, {
            preserveScroll: true,
            onSuccess: () => form.reset(),
            onError: (found) => reentry.askIfNeeded(found, send),
        });
    }

    return (
        <form noValidate className="mt-5 grid gap-4 sm:grid-cols-[minmax(0,1fr)_13rem_auto] sm:items-start" onSubmit={(event: FormEvent) => {
            event.preventDefault();
            send();
        }}>
            <Field id="outside-person" label="Open it to" error={errors.person}>
                <Select value={data.person} onValueChange={(person) => setData('person', person)}>
                    <SelectTrigger id="outside-person" className="w-full min-w-0" {...wrong('outside-person', errors.person)}><SelectValue placeholder="Choose someone outside" /></SelectTrigger>
                    <SelectContent>{people.map(({ id, name, email }) => <SelectItem key={id} value={id}>{name} ({email})</SelectItem>)}</SelectContent>
                </Select>
            </Field>
            <Field id="outside-may" label="They may" error={errors.may}>
                <Select value={data.may} onValueChange={(may) => setData('may', may)}>
                    <SelectTrigger id="outside-may" className="w-full" {...wrong('outside-may', errors.may)}><SelectValue /></SelectTrigger>
                    <SelectContent>{MAY.map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
                </Select>
            </Field>
            <div className="sm:pt-6">
                <Button type="submit" variant="outline" disabled={form.processing || data.person === ''}>{form.processing ? 'Opening…' : 'Open to them'}</Button>
            </div>
            {reentry.dialog}
        </form>
    );
}
