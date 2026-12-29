// The industry packs our staff build (W13.1, D-238).
import { Head, Link, useForm } from '@inertiajs/react';
import { Plus } from 'lucide-react';
import { type FormEvent, useCallback } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { Field, wrong } from '@/components/form-field';
import { InPlace, useOneOpen } from '@/components/in-place';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { FormButtons } from '@/components/version-actions';
import ConsoleLayout from '@/layouts/ConsoleLayout';
import { formatDate } from '@/lib/format';
import { type PackRow, packState } from '@/lib/packs';

export default function Packs({ packs }: { packs: PackRow[] }) {
    const { open, toggle, close } = useOneOpen<'new'>(useCallback(() => document.querySelector<HTMLElement>('[data-new-pack]'), []));
    return (
        <ConsoleLayout>
            <Head title="Industry packs · Staff console" />
            <div className="flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">Industry packs</h1>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">Document types, Folders and a word for a Project that a company adds in one go. Companies see a pack once it is published.</p>
                </div>
                <Button data-new-pack aria-expanded={open === 'new'} onClick={() => toggle('new')}><Plus aria-hidden /> New pack</Button>
            </div>
            <FlashStatus />
            {open === 'new' && <InPlace as="h2" title="New pack" onClose={close}><NewPack onClose={close} /></InPlace>}
            {packs.length === 0 ? (
                open !== 'new' && <p className="mt-6 rounded-lg border bg-card p-5 text-sm text-muted-foreground">No packs yet.</p>
            ) : (
                <ul aria-label="Industry packs" className="mt-6 divide-y rounded-lg border bg-card">
                    {packs.map((pack) => {
                        const { tone, label } = packState(pack);
                        return (
                            <li key={pack.id} className="px-5 py-3.5 text-sm sm:px-6">
                                <p className="flex flex-wrap items-center gap-x-3 gap-y-1">
                                    <Link href={`/console/packs/${pack.id}`} className="rounded-sm font-medium break-words underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{pack.name}</Link>
                                    <StatusLabel tone={tone}>{label}</StatusLabel>
                                </p>
                                {pack.published_at && <p className="mt-0.5 text-muted-foreground">Published {formatDate(pack.published_at)}</p>}
                            </li>
                        );
                    })}
                </ul>
            )}
        </ConsoleLayout>
    );
}

function NewPack({ onClose }: { onClose: () => void }) {
    const form = useForm({ name: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/console/packs');
    }
    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <Field id="pack-name" label="Name" hint="Whom it is for, such as Accounting and bookkeeping firms." error={form.errors.name}>
                <Input id="pack-name" autoComplete="off" maxLength={80} value={form.data.name} {...wrong('pack-name', form.errors.name, true)} onChange={(event) => form.setData('name', event.target.value)} />
            </Field>
            <FormButtons busy={form.processing} submitLabel="Start pack" busyLabel="Starting…" onClose={onClose} />
        </form>
    );
}
