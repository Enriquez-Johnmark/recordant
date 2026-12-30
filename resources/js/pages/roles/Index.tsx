// The Roles page (W7.1, D-165): what each role allows and who has it. Admin
// is always the same; Staff, Viewer and the company's own roles can be
// changed, and the company's own deleted once nobody has them. A new role
// starts from one that exists, and is on no Folder's list. Every change asks
// for the password again when it was not typed in the last 10 minutes (W1.9).
import { Head, router, useForm } from '@inertiajs/react';
import { Plus } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { FlashStatus } from '@/components/flash-status';
import { InPlace, useOneOpen } from '@/components/in-place';
import { PeopleTabs } from '@/components/people-tabs';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import CompanyLayout from '@/layouts/CompanyLayout';
import { canDelete, type RoleRow, roleUse } from '@/lib/people';

type Ability = { name: string; label: string };
type Props = { roles: RoleRow[]; abilities: Ability[]; most: number };

/** What each ability means, under its name. */
const NAMES: Record<string, string> = {
    use: 'Work here',
    download: 'Download originals',
    export: 'Export',
    admin: 'Run the company',
    inbox_review: 'Review everyone’s Inbox',
    connect: 'Connect other software',
};

const MEANS: Record<string, string> = {
    use: 'Every role has this. To stop someone working here, deactivate them.',
    download: 'Save a copy of a Document’s original file.',
    export: 'Take lists out, such as the Activity log as CSV.',
    inbox_review: 'See and file what other people sent to the Inbox.',
    connect: 'Make a key for other software, which then works in their name.',
    admin: 'People, roles, settings, and every Folder except Confidential ones.',
};

const newRoleButton = () => document.querySelector<HTMLElement>('[data-new-role]');

export default function Index({ roles, abilities, most }: Props) {
    const { open, toggle, close } = useOneOpen<string>(newRoleButton);
    const staff = roles.find((role) => role.preset === 'staff') ?? roles[0];

    return (
        <CompanyLayout>
            <Head title="Roles" />

            <div className="flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">Roles</h1>
                    <p className="mt-1 text-sm text-muted-foreground">What people can do here. Which Folders they can open is set on each Folder.</p>
                </div>
                {roles.length < most && open !== 'new' && (
                    <Button data-new-role aria-expanded={false} onClick={() => toggle('new')}><Plus aria-hidden /> New role</Button>
                )}
            </div>

            <PeopleTabs current="/roles" />
            <FlashStatus />

            {open === 'new' && staff && (
                <InPlace as="h2" title="New role" hint="It is on no Folder’s list yet: add it to the Folders it should open." onClose={close}>
                    <RoleForm abilities={abilities} from={staff} roles={roles} onClose={close} />
                </InPlace>
            )}

            <ul className="mt-6 divide-y rounded-lg border bg-card">
                {roles.map((role) => (
                    <RoleItem key={role.id} role={role} abilities={abilities} editing={open === role.id} onEdit={() => toggle(role.id)} onClose={close} />
                ))}
            </ul>
        </CompanyLayout>
    );
}

function RoleItem({ role, abilities, editing, onEdit, onClose }: { role: RoleRow; abilities: Ability[]; editing: boolean; onEdit: () => void; onClose: () => void }) {
    const [confirming, setConfirming] = useState(false);
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string | null>(null);
    const confirmButton = useRef<HTMLButtonElement>(null);
    const deleteButton = useRef<HTMLButtonElement>(null);
    const reentry = useReentry();
    const allowed = abilities.filter((ability) => role.abilities.includes(ability.name)).map((ability) => NAMES[ability.name] ?? ability.label);

    useEffect(() => {
        if (confirming) confirmButton.current?.focus();
    }, [confirming]);

    function remove() {
        setBusy(true);
        setProblem(null);
        router.delete(`/roles/${role.id}`, {
            preserveScroll: true,
            onSuccess: () => requestAnimationFrame(() => newRoleButton()?.focus()),
            onError: (errors) => reentry.askIfNeeded(errors, remove) || setProblem(errors.role ?? 'That didn’t work. Reload the page and try again.'),
            onFinish: () => setBusy(false),
        });
    }

    return (
        <li className="px-4 py-4 sm:px-5">
            <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
                <div className="min-w-0 basis-72 grow">
                    <h2 className="text-sm font-medium break-words">{role.name}</h2>
                    <p className="mt-1 text-sm text-muted-foreground">{allowed.join(' · ')}</p>
                    <p className="mt-1 text-xs text-muted-foreground">{roleUse(role)}</p>
                </div>
                {role.preset === 'admin' ? (
                    <p className="text-xs text-muted-foreground">Always the same</p>
                ) : !confirming && (
                    <div className="flex gap-2">
                        <Button variant="outline" size="sm" aria-expanded={editing} onClick={onEdit}>Edit<span className="sr-only"> {role.name}</span></Button>
                        {canDelete(role) && (
                            <Button ref={deleteButton} variant="ghost" size="sm" onClick={() => setConfirming(true)}>Delete<span className="sr-only"> {role.name}</span></Button>
                        )}
                    </div>
                )}
            </div>
            {confirming && (
                <fieldset className="mt-3 grid gap-2">
                    <legend className="sr-only">Delete {role.name}?</legend>
                    <p className="max-w-prose text-sm">Nobody has this role, so nobody loses anything. It also leaves the lists of the Folders it is on.</p>
                    <FieldError message={problem ?? undefined} />
                    <div className="flex flex-wrap gap-2">
                        <Button ref={confirmButton} variant="destructive" size="sm" disabled={busy} onClick={remove}>{busy ? 'Deleting…' : 'Delete role'}</Button>
                        <Button variant="ghost" size="sm" disabled={busy} onClick={() => {
                            setConfirming(false);
                            requestAnimationFrame(() => deleteButton.current?.focus());
                        }}>Keep it</Button>
                    </div>
                </fieldset>
            )}
            {editing && (
                <div className="mt-4 border-t pt-4">
                    <RoleForm role={role} abilities={abilities} from={role} onClose={onClose} />
                </div>
            )}
            {reentry.dialog}
        </li>
    );
}

/** Add a role, starting from one of `roles`, or change `role`. */
function RoleForm({ role, abilities, from, roles = [], onClose }: { role?: RoleRow; abilities: Ability[]; from: RoleRow; roles?: RoleRow[]; onClose: () => void }) {
    const form = useForm({ name: role?.name ?? '', abilities: from.abilities });
    const [source, setSource] = useState(from.id);
    const nameInput = useRef<HTMLInputElement>(null);
    const reentry = useReentry();
    const id = role ? `role-${role.id}` : 'role-new';

    useEffect(() => nameInput.current?.focus(), []);

    function startFrom(next: string) {
        setSource(next);
        const chosen = roles.find((each) => each.id === next);
        if (chosen) form.setData('abilities', chosen.abilities);
    }

    function send() {
        form.post(role ? `/roles/${role.id}` : '/roles', {
            preserveScroll: true,
            onSuccess: onClose,
            onError: (errors) => reentry.askIfNeeded(errors, send),
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send();
    }

    const problem = form.errors.abilities ?? (form.errors as Record<string, string | undefined>).role;
    return (
        <form onSubmit={submit} noValidate className="grid gap-5">
            <div className="grid gap-x-4 gap-y-5 sm:grid-cols-2">
                <div className="grid content-start gap-1.5">
                    <Label htmlFor={`${id}-name`}>Name</Label>
                    <Input id={`${id}-name`} ref={nameInput} autoComplete="off" maxLength={60} value={form.data.name} aria-invalid={form.errors.name ? true : undefined}
                        onChange={(e) => form.setData('name', e.target.value)} />
                    <FieldError message={form.errors.name} />
                </div>
                {!role && (
                    <div className="grid content-start gap-1.5">
                        <Label htmlFor={`${id}-from`}>Start from</Label>
                        <Select value={source} onValueChange={startFrom}>
                            <SelectTrigger id={`${id}-from`} className="w-full"><SelectValue /></SelectTrigger>
                            <SelectContent>{roles.map((each) => <SelectItem key={each.id} value={each.id}>{each.name}</SelectItem>)}</SelectContent>
                        </Select>
                    </div>
                )}
            </div>
            <fieldset>
                <legend className="text-sm font-medium">What it allows</legend>
                <div className="mt-3 grid gap-3">
                    {abilities.map((ability) => (
                        <label key={ability.name} htmlFor={`${id}-${ability.name}`} className="flex items-start gap-2 text-sm">
                            <input id={`${id}-${ability.name}`} type="checkbox" className="mt-0.5 size-4 shrink-0 accent-primary"
                                checked={ability.name === 'use' || form.data.abilities.includes(ability.name)} disabled={ability.name === 'use'}
                                onChange={(e) => form.setData('abilities', e.target.checked
                                    ? [...form.data.abilities, ability.name]
                                    : form.data.abilities.filter((name) => name !== ability.name))} />
                            <span>
                                {NAMES[ability.name] ?? ability.label}
                                <span className="block text-xs text-muted-foreground">{MEANS[ability.name]}</span>
                            </span>
                        </label>
                    ))}
                </div>
                {problem && <div className="mt-3"><FieldError message={problem} /></div>}
            </fieldset>
            <div className="flex gap-2">
                <Button type="submit" disabled={form.processing}>{form.processing ? 'Saving…' : role ? 'Save role' : 'Add role'}</Button>
                <Button type="button" variant="ghost" onClick={onClose}>Cancel</Button>
            </div>
            {reentry.dialog}
        </form>
    );
}
