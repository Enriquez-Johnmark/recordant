// One industry pack (W13.1, D-238): all that it adds, each part to tick,
// before a company's admin switches it on or takes what a newer version has.
// What the company has already is said and never changed.
import { Head, Link, useForm } from '@inertiajs/react';
import { ArrowLeft } from 'lucide-react';
import { type FormEvent, type ReactNode, useState } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { useProjectWord } from '@/components/project-parts';
import { StatusLabel } from '@/components/status-label';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import CompanyLayout from '@/layouts/CompanyLayout';
import { atFirst, canAdd, type Chosen, hasNew, listed, newInType, type Offer, type OfferedFolder, type OfferedType, some, standingLine, tick, tickFolder, tickType } from '@/lib/packs';
import { ruleLine } from '@/lib/retention';

export default function Show({ pack }: { pack: Offer }) {
    // Another version, or the pack on or off, is another form.
    return (
        <CompanyLayout>
            <Head title={pack.name} />
            <Link href="/packs" className="inline-flex items-center gap-1.5 rounded-sm text-sm text-muted-foreground hover:text-foreground"><ArrowLeft aria-hidden className="size-3.5" />Industry packs</Link>
            <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-1">
                <h1 className="text-2xl font-semibold tracking-tight break-words">{pack.name}</h1>
                {pack.on && <StatusLabel tone="ok">On</StatusLabel>}
            </div>
            <p className="mt-1 max-w-prose text-sm break-words whitespace-pre-line text-muted-foreground">{pack.about}</p>
            <FlashStatus />
            <Choosing key={`${pack.number}-${pack.on}-${pack.news}`} pack={pack} />
        </CompanyLayout>
    );
}

function Choosing({ pack }: { pack: Offer }) {
    const form = useForm<Chosen & { pack?: string }>(atFirst(pack));
    const errors = form.errors as Partial<Record<string, string>>;
    const chosen = form.data;
    const refused = errors.pack ?? errors.folders;
    const { one } = useProjectWord();
    const canChoose = !pack.withdrawn;
    const anything = canChoose && (pack.word !== null || pack.types.some((type) => canAdd(type.standing) || hasNew(type) || type.keep !== null) || pack.folders.some((folder) => canAdd(folder.standing)));

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/packs/${pack.id}`, { preserveScroll: 'errors' });
    }

    return (
        <form onSubmit={submit} noValidate>
            {pack.withdrawn && <p className="mt-4 max-w-prose text-sm">This pack is no longer offered. What you have of it stays yours.</p>}
            {pack.news && <p className="mt-4 max-w-prose text-sm">A newer version came out. What is new is ticked; clear what you do not want. What you have stays as it is.</p>}

            {pack.word && canChoose && (
                <Part title={`Your word for ${pack.word.now.many}`}>
                    <li className="px-5 py-3.5 sm:px-6">
                        <Tick id="word" checked={chosen.word} onChange={(on) => form.setData('word', on)} label={`Call them ${pack.word.word.many}`}>
                            You call them {pack.word.now.many} now. Every page changes; no record does.
                        </Tick>
                    </li>
                </Part>
            )}
            {pack.types.length > 0 && (
                <Part title="Document types" hint="Each can be renamed, changed or retired later, as one you made yourself.">
                    {pack.types.map((type) => <TypePart key={type.key} type={type} chosen={chosen} canChoose={canChoose} project={one} onChange={form.setData} />)}
                </Part>
            )}
            {pack.folders.length > 0 && (
                <Part title="Folders" hint="Only admins can open a new Folder until you let others in. One inside another opens for whoever can open that.">
                    {pack.folders.map((folder) => (
                        <FolderPart key={folder.key} folder={folder} checked={chosen.folders.includes(folder.key)} canChoose={canChoose}
                            onChange={(on) => form.setData('folders', tickFolder(pack.folders, chosen.folders, folder.key, on))} />
                    ))}
                </Part>
            )}

            {refused && <Alert variant="destructive" className="mt-6 max-w-prose"><AlertDescription>{refused}</AlertDescription></Alert>}
            <div className="mt-6 flex flex-wrap items-center gap-3">
                {canChoose && (!pack.on || anything) && (
                    <Button type="submit" disabled={form.processing || (!some(chosen) && !pack.news)}>
                        {form.processing ? 'Adding…' : !pack.on ? 'Switch on' : pack.news && !some(chosen) ? 'Add nothing' : 'Add what is ticked'}
                    </Button>
                )}
                {pack.on && <SwitchOff pack={pack} />}
            </div>
        </form>
    );
}

function Part({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
    return (
        <section aria-label={title} className="mt-6 rounded-lg border bg-card">
            <div className="border-b px-5 py-4 sm:px-6">
                <h2 className="text-base font-semibold">{title}</h2>
                {hint && <p className="mt-1 max-w-prose text-sm text-muted-foreground">{hint}</p>}
            </div>
            <ul aria-label={title} className="divide-y">{children}</ul>
        </section>
    );
}

function Tick({ id, checked, onChange, label, children }: { id: string; checked: boolean; onChange: (on: boolean) => void; label: string; children?: ReactNode }) {
    return (
        <div className="flex items-start gap-2.5 text-sm">
            <input id={id} type="checkbox" checked={checked} aria-describedby={children ? `${id}-note` : undefined} onChange={(event) => onChange(event.target.checked)} className="mt-0.5 size-4 shrink-0 accent-primary" />
            <div className="min-w-0">
                <label htmlFor={id} className="font-medium break-words">{label}</label>
                {children && <div id={`${id}-note`} className="mt-0.5 max-w-prose break-words text-muted-foreground">{children}</div>}
            </div>
        </div>
    );
}

function TypePart({ type, chosen, canChoose, project, onChange }: { type: OfferedType; chosen: Chosen; canChoose: boolean; project: string; onChange: (chosen: Chosen) => void }) {
    const line = standingLine(type, 'Document type');
    const adding = chosen.types.includes(type.key);
    const about = (
        <>
            {type.aliases.length > 0 && <p>Also: {type.aliases.join(', ')}</p>}
            <p>{type.fields.length > 0 ? `Asks for: ${listed(type.fields)}` : 'Asks only for the standard details.'}</p>
            {type.facts.length > 0 && <p>Usual Facts: {type.facts.join(', ')}</p>}
        </>
    );
    return (
        <li className="px-5 py-3.5 sm:px-6">
            {canAdd(type.standing) && canChoose
                ? <Tick id={`type-${type.key}`} checked={adding} onChange={(on) => onChange(tickType(chosen, type.key, on))} label={type.name}>{about}</Tick>
                : <Without label={type.name} line={line}>{type.standing === 'name_taken' && about}</Without>}
            {canChoose && (hasNew(type) || (type.keep && (adding || type.standing === 'there'))) && (
                <div className="mt-3 grid gap-3 pl-6.5">
                    {hasNew(type) && (
                        <Tick id={`fields-${type.key}`} checked={chosen.fields.includes(type.key)} onChange={(on) => onChange(tick(chosen, 'fields', type.key, on))} label={newInType(type).label}>{newInType(type).note}</Tick>
                    )}
                    {type.keep && (
                        <Tick id={`keep-${type.key}`} checked={chosen.keep.includes(type.key)} onChange={(on) => onChange(tick(chosen, 'keep', type.key, on))} label={`Keep for ${ruleLine(type.keep, project)}`}>
                            {type.keep.source}. This is a suggestion: ask your lawyer or tax adviser first. Nothing is ever deleted by itself.
                        </Tick>
                    )}
                </div>
            )}
        </li>
    );
}

/** A part that can't be ticked, in line with those that can. */
function Without({ label, line, children }: { label: string; line: string | null; children?: ReactNode }) {
    return (
        <div className="min-w-0 pl-6.5 text-sm">
            <p className="font-medium break-words">{label}</p>
            {line && <p className="mt-0.5 break-words">{line}</p>}
            {children && <div className="mt-0.5 max-w-prose break-words text-muted-foreground">{children}</div>}
        </div>
    );
}

function FolderPart({ folder, checked, canChoose, onChange }: { folder: OfferedFolder; checked: boolean; canChoose: boolean; onChange: (on: boolean) => void }) {
    return (
        <li className={folder.parent === null ? 'px-5 py-3 sm:px-6' : 'py-3 pr-5 pl-11.5 sm:pr-6 sm:pl-12.5'}>
            {canAdd(folder.standing) && canChoose
                ? <Tick id={`folder-${folder.key}`} checked={checked} onChange={onChange} label={folder.name} />
                : <Without label={folder.name} line={standingLine(folder, 'Folder')} />}
        </li>
    );
}

function SwitchOff({ pack }: { pack: Offer }) {
    const form = useForm({});
    const [asking, setAsking] = useState(false);
    return (
        <>
            <Button type="button" variant="outline" onClick={() => setAsking(true)}>Switch off</Button>
            <Dialog open={asking} onOpenChange={setAsking}>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>Switch off “{pack.name}”?</DialogTitle>
                        <DialogDescription>The Document types it added are deleted, also those you renamed. One that a Document, an open request or a checklist uses stays, and so do all Folders.</DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <Button type="button" variant="ghost" onClick={() => setAsking(false)}>Keep it on</Button>
                        <Button type="button" variant="destructive" disabled={form.processing} onClick={() => form.delete(`/packs/${pack.id}`, { onError: () => setAsking(false) })}>{form.processing ? 'Switching off…' : 'Switch off'}</Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </>
    );
}
