// What a Contact or a Project should have and still needs (W10.3, D-231): its
// checklist, and the Documents someone is asked for. Whoever may change it
// asks, attaches what was asked for and chooses the list; everyone else reads
// how the list stands. It counts only what the reader can open, and says so to
// everyone in the same words (D-056).
import { router, useForm } from '@inertiajs/react';
import { Paperclip, Send } from 'lucide-react';
import { type FormEvent, useCallback, useRef, useState } from 'react';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { useOneOpen } from '@/components/in-place';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectGroup, SelectItem, SelectLabel, SelectTrigger, SelectValue } from '@/components/ui/select';
import { FormButtons } from '@/components/version-actions';
import { whoName } from '@/lib/document-page';
import type { Attach } from '@/lib/record-documents';
import { askedLine, type OpenRequest, progress, type RecordChecklist, type Requests, STANDINGS, wanted } from '@/lib/requests';

const NONE = 'none';
/** Before the id of someone outside, in the list of whom to ask. */
const OUTSIDE = 'outside:';

export function RecordNeeds({ path, checklist, requests, attach, answering, onAnswer }: {
    /** The address of the page. */
    path: string;
    checklist: RecordChecklist;
    /** None for someone who may only look. */
    requests: Requests | null;
    /** None for someone who can file nowhere. */
    attach: Attach | null;
    /** The request the open form attaches a file for. */
    answering: OpenRequest | null;
    onAnswer: (request: OpenRequest) => void;
}) {
    const title = useRef<HTMLHeadingElement>(null);
    const { open, toggle, close } = useOneOpen<'list' | 'ask'>(useCallback(() => title.current, []));
    /** The type the form to ask starts with. */
    const [type, setType] = useState('');
    const canChoose = requests !== null && checklist.offered.length > 0;

    function ask(id: string) {
        setType(id);
        if (open !== 'ask') toggle('ask');
    }

    return (
        <>
            {(checklist.chosen !== null || canChoose) && (
                <section aria-labelledby="checklist-title" className="min-w-0 rounded-lg border bg-card">
                    <div className="flex flex-wrap items-start justify-between gap-3 p-5">
                        <div className="min-w-0">
                            <h2 id="checklist-title" className="text-base font-semibold break-words">Checklist{checklist.name && `: ${checklist.name}`}</h2>
                            <p className="mt-1 max-w-prose text-sm text-muted-foreground tabular-nums">
                                {checklist.chosen === null ? 'None yet. Choose one to see which Document types are missing.' : <>{progress(checklist.types)} Only linked Documents you can open, with an Official Version, count.</>}
                            </p>
                        </div>
                        {canChoose && <Button variant="outline" size="sm" aria-expanded={open === 'list'} onClick={() => toggle('list')}>{checklist.chosen === null ? 'Choose a checklist' : 'Change checklist'}</Button>}
                    </div>
                    {open === 'list' && <ChooseList path={path} checklist={checklist} onClose={close} />}
                    {checklist.types.length > 0 && (
                        <ul aria-labelledby="checklist-title" className="divide-y border-t">
                            {checklist.types.map((one) => {
                                const { label, tone } = STANDINGS[one.standing];
                                const asked = requests?.open.find(({ type_id }) => type_id === one.id);
                                return (
                                    <li key={one.id} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 px-5 py-2.5 text-sm">
                                        <div className="min-w-0 basis-52 grow">
                                            <p className="break-words">{one.name}</p>
                                            {asked && <p className="mt-0.5 text-xs break-words text-muted-foreground">Asked of {whoName(asked.of)}</p>}
                                        </div>
                                        <div className="flex flex-wrap items-center gap-2">
                                            {requests && one.standing !== 'there' && !asked && !one.retired && <Button variant="ghost" size="sm" onClick={() => ask(one.id)}>Ask for it<span className="sr-only"> ({one.name})</span></Button>}
                                            <StatusLabel tone={tone}>{label}</StatusLabel>
                                        </div>
                                    </li>
                                );
                            })}
                        </ul>
                    )}
                </section>
            )}

            {requests && (
                <section aria-labelledby="requests-title" className="min-w-0 rounded-lg border bg-card">
                    <div className="flex flex-wrap items-start justify-between gap-3 p-5">
                        <div className="min-w-0">
                            <h2 ref={title} tabIndex={-1} id="requests-title" className="text-base font-semibold outline-none">Requests</h2>
                            <p className="mt-1 max-w-prose text-sm text-muted-foreground">{requests.open.length > 0 ? 'Documents someone is asked for. One is done when a file sent for it is filed.' : 'Nobody is asked for a Document.'}</p>
                        </div>
                        <Button variant="outline" size="sm" aria-expanded={open === 'ask'} onClick={() => {
                            setType('');
                            toggle('ask');
                        }}><Send aria-hidden /> Ask for a Document</Button>
                    </div>
                    {open === 'ask' && <Ask key={type} path={path} type={type} types={attach?.document_types ?? []} people={requests.people} outside={requests.outside} onClose={close} />}
                    {requests.open.length > 0 && (
                        <ul aria-labelledby="requests-title" className="divide-y border-t">
                            {requests.open.map((request) => (
                                <OpenRow key={request.id} request={request} canAttach={attach !== null} current={answering?.id === request.id} onAnswer={() => onAnswer(request)} onCancelled={() => title.current?.focus()} />
                            ))}
                        </ul>
                    )}
                </section>
            )}
        </>
    );
}

function OpenRow({ request, canAttach, current, onAnswer, onCancelled }: { request: OpenRequest; canAttach: boolean; current: boolean; onAnswer: () => void; onCancelled: () => void }) {
    const what = wanted(request);
    return (
        <li className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2 px-5 py-3 text-sm">
            <div className="min-w-0 basis-60 grow">
                <p className="font-medium break-words">{what}</p>
                <p className="mt-0.5 break-words text-muted-foreground">{askedLine(request)}</p>
            </div>
            <div className="flex flex-wrap items-center gap-2">
                {request.overdue && <StatusLabel tone="warn">Overdue</StatusLabel>}
                {canAttach && <Button variant="outline" size="sm" aria-expanded={current} onClick={onAnswer}><Paperclip aria-hidden /> Attach it<span className="sr-only"> ({what})</span></Button>}
                {request.can_cancel && <CancelRequest id={request.id} what={what} onCancelled={onCancelled} />}
            </div>
        </li>
    );
}

/** Cancels it at once: nothing is lost, and one can ask again. */
export function CancelRequest({ id, what, onCancelled }: { id: string; what: string; onCancelled: () => void }) {
    const [busy, setBusy] = useState(false);
    return (
        <Button variant="ghost" size="sm" disabled={busy} onClick={() => router.delete(`/requests/${id}`, {
            preserveScroll: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            // The row is gone, and its button with it.
            onSuccess: () => requestAnimationFrame(onCancelled),
        })}>{busy ? 'Cancelling…' : 'Cancel request'}<span className="sr-only"> ({what})</span></Button>
    );
}

function Ask({ path, type, types, people, outside, onClose }: { path: string; type: string; types: { id: string; name: string }[]; people: Requests['people']; outside: Requests['outside']; onClose: () => void }) {
    const form = useForm({ document_type: type, needed: '', person: '', due_on: '' });
    const { data, setData, errors } = form;
    const element = useRef<HTMLFormElement>(null);
    const toFirstWrong = useFirstWrong(element);
    const first = useCallback((button: HTMLButtonElement | null) => button?.focus(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform(({ person, ...sent }) => ({ ...sent, ...(person.startsWith(OUTSIDE) ? { person: null, outside: person.slice(OUTSIDE.length) } : { person: person ? Number(person) : null, outside: null }) }) as never);
        form.post(`${path}/requests`, { preserveScroll: true, onSuccess: onClose, onError: toFirstWrong });
    }

    return (
        <section aria-label="Ask for a Document" className="border-t p-5">
            <form ref={element} onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
                <Field id="ask-type" label="Document type" error={errors.document_type}>
                    <Select value={data.document_type} onValueChange={(id) => setData('document_type', id)}>
                        <SelectTrigger ref={type ? undefined : first} id="ask-type" className="w-full min-w-0" {...wrong('ask-type', errors.document_type)}><SelectValue placeholder="Choose one" /></SelectTrigger>
                        <SelectContent>{types.map(({ id, name }) => <SelectItem key={id} value={id}>{name}</SelectItem>)}</SelectContent>
                    </Select>
                </Field>
                <Field id="ask-person" label="Who to ask" error={errors.person} hint={outside.length > 0 ? 'People who can file Documents, and those with your client portal, who are told by email and send it there. It gives nobody access.' : 'People who can file Documents. It gives them no access.'}>
                    <Select value={data.person} onValueChange={(id) => setData('person', id)}>
                        <SelectTrigger ref={type ? first : undefined} id="ask-person" className="w-full min-w-0" {...wrong('ask-person', errors.person, true)}><SelectValue placeholder="Choose one" /></SelectTrigger>
                        <SelectContent>
                            <SelectGroup>
                                {outside.length > 0 && <SelectLabel>In the company</SelectLabel>}
                                {people.map(({ id, name, email }) => <SelectItem key={id} value={String(id)}>{email ? `${name} (${email})` : name}</SelectItem>)}
                            </SelectGroup>
                            {outside.length > 0 && (
                                <SelectGroup>
                                    <SelectLabel>Outside the company</SelectLabel>
                                    {outside.map(({ id, name, email }) => <SelectItem key={id} value={`${OUTSIDE}${id}`}>{name} ({email})</SelectItem>)}
                                </SelectGroup>
                            )}
                        </SelectContent>
                    </Select>
                </Field>
                <Field id="ask-needed" label="What is needed (optional)" error={errors.needed} hint="Such as “The 2027 one, stamped”. It goes away once the request is done.">
                    <Input id="ask-needed" maxLength={200} autoComplete="off" value={data.needed} {...wrong('ask-needed', errors.needed, true)} onChange={(e) => setData('needed', e.target.value)} />
                </Field>
                <Field id="ask-due" label="Needed by (optional)" error={errors.due_on} hint="They are reminded three days before, and on the day.">
                    <Input id="ask-due" type="date" className="w-fit" value={data.due_on} {...wrong('ask-due', errors.due_on, true)} onChange={(e) => setData('due_on', e.target.value)} />
                </Field>
                <FormButtons busy={form.processing} submitLabel="Send request" busyLabel="Sending…" onClose={onClose} />
            </form>
        </section>
    );
}

function ChooseList({ path, checklist, onClose }: { path: string; checklist: RecordChecklist; onClose: () => void }) {
    const form = useForm({ checklist: checklist.chosen ?? NONE });
    const first = useCallback((button: HTMLButtonElement | null) => button?.focus(), []);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((sent) => ({ checklist: sent.checklist === NONE ? null : sent.checklist }) as never);
        form.post(`${path}/checklist`, { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <section aria-label="Choose a checklist" className="border-t p-5">
            <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
                <Field id="record-checklist" label="Checklist" error={form.errors.checklist}>
                    <Select value={form.data.checklist} onValueChange={(id) => form.setData('checklist', id)}>
                        <SelectTrigger ref={first} id="record-checklist" className="w-full min-w-0" {...wrong('record-checklist', form.errors.checklist)}><SelectValue /></SelectTrigger>
                        <SelectContent>
                            <SelectItem value={NONE}>None</SelectItem>
                            {checklist.offered.map(({ id, name }) => <SelectItem key={id} value={id}>{name}</SelectItem>)}
                        </SelectContent>
                    </Select>
                </Field>
                <FormButtons busy={form.processing} submitLabel="Save checklist" busyLabel="Saving…" onClose={onClose} />
            </form>
        </section>
    );
}
