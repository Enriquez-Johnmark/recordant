// What a Document says of a Contact or a Project (W14.12, D-222): the list on
// its page, and the forms that record a Fact and change one. A Fact is never
// edited: a change records what became of it, and its history stays.
import { Link, router, useForm } from '@inertiajs/react';
import { type FormEvent, useEffect, useId, useRef, useState } from 'react';
import { AmountInput } from '@/components/amount-input';
import { ContactPicker } from '@/components/contact-picker';
import { FieldError } from '@/components/field-error';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { InPlace } from '@/components/in-place';
import { useProjectWord } from '@/components/project-parts';
import { ProposedFacts } from '@/components/proposed-facts';
import { RecordPicker } from '@/components/record-picker';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { FormButtons, type OpenForm } from '@/components/version-actions';
import { asksAtOnce, type FactProposal, type ProposedFacts as Proposed, typedFrom } from '@/lib/fact-proposals';
import { asUsual, type DocumentFacts, EARLIER, type Fact, type FactKind, factsUrl, KINDS, newFact, notRecorded, onlyLink, periodLine, type TypedFact, typedOf, type UsualFact, valueLine } from '@/lib/facts';
import { type DocumentLink, type FoundProject, type LinkTo, projectChoices } from '@/lib/links';

type Props = {
    document: string;
    says: DocumentFacts;
    links: DocumentLink[];
    /** They have Contribute here. */
    canRecord: boolean;
    open: OpenForm | null;
    onToggle: (form: OpenForm) => void;
    onClose: () => void;
    /** What AI proposes, from Contribute (W14.15). */
    proposed?: Proposed | undefined;
    /** Shows a page of the Official Version. */
    onPage: (page: number) => void;
};

export function Facts({ document, says, links, canRecord, open, onToggle, onClose, proposed, onPage }: Props) {
    const { facts, source, usual } = says;
    const { many } = useProjectWord();
    /** What the form starts with, once someone chose what is still to record. */
    const [chosen, setChosen] = useState('');
    const checking = proposed?.proposals.find(({ id }) => open === `proposal:${id}`);
    const waiting = new Set(proposed?.proposals.map(({ name }) => name.toLowerCase()));
    const missing = notRecorded(says).filter(({ name }) => !waiting.has(name.toLowerCase()));

    function record(name: string) {
        setChosen(name);
        if (open !== 'fact' || name === chosen) onToggle('fact');
    }

    return (
        <>
            {facts.length === 0 && <p className="mt-1 text-sm text-muted-foreground">What this Document says of your Contacts and {many}, and from when, such as the monthly rent.</p>}
            {facts.length > 0 && (
                <ul className="mt-3 divide-y border-t">
                    {facts.map((fact) => (
                        <li key={fact.id} className="py-3 text-sm">
                            <div className="flex items-start justify-between gap-2">
                                <div className="min-w-0">
                                    <p className="text-xs break-words text-muted-foreground">
                                        {fact.name},{' '}
                                        {fact.about.deleted ? `${fact.about.name} (deleted)` : <Link href={factsUrl(fact.about)} className="rounded-sm text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-ring">{fact.about.name}</Link>}
                                    </p>
                                    <p className="mt-0.5 font-medium break-words tabular-nums">{valueLine(fact)}</p>
                                    <p className="mt-0.5 text-xs text-muted-foreground tabular-nums">{[periodLine(fact), ...pagesHere(fact, document)].filter(Boolean).join(' · ')}</p>
                                </div>
                                {canRecord && fact.can_change && (
                                    <Button variant="ghost" size="sm" className="-mt-1.5 -mr-2 shrink-0" aria-expanded={open === `fact:${fact.id}`} aria-label={`Change ${fact.name}, ${valueLine(fact)}`} onClick={() => onToggle(`fact:${fact.id}`)}>Change</Button>
                                )}
                            </div>
                            {!fact.stands && <div className="mt-2"><StatusLabel tone="warn">Its Version is no longer Official</StatusLabel></div>}
                            {open === `fact:${fact.id}` && (
                                <InPlace as="h3" title={`Change ${fact.name}`} onClose={onClose}><ChangeForm document={document} fact={fact} source={source} onClose={onClose} /></InPlace>
                            )}
                        </li>
                    ))}
                </ul>
            )}
            {canRecord && source && proposed && (
                <ProposedFacts document={document} proposed={proposed} open={checking?.id ?? null} onCheck={(id) => onToggle(`proposal:${id}`)} onPage={onPage}
                    form={checking && (
                        <InPlace as="h4" title={`Record ${checking.name}`} hint={`From page ${checking.page} of v${source.number}. Change what is not right.`} onClose={onClose}>
                            <FactForm key={checking.id} document={document} source={source} about={checking.about ?? onlyLink(links)} proposal={checking} onClose={onClose} />
                        </InPlace>
                    )} />
            )}
            {canRecord && source && missing.length > 0 && (
                <div className="mt-4">
                    <p id="facts-missing" className="text-xs text-muted-foreground">Usual for this type and not recorded yet:</p>
                    <ul aria-labelledby="facts-missing" className="mt-2 flex flex-wrap gap-1.5">
                        {missing.map(({ name }) => (
                            <li key={name} className="max-w-full">
                                <Button variant="outline" size="sm" className="h-auto max-w-full py-1 text-left break-words whitespace-normal" aria-expanded={open === 'fact' && chosen === name} aria-label={`Record ${name}`} onClick={() => record(name)}>{name}</Button>
                            </li>
                        ))}
                    </ul>
                </div>
            )}
            {canRecord && (source
                ? <Button variant="outline" size="sm" className="mt-4" aria-expanded={open === 'fact' && chosen === ''} onClick={() => record('')}>Record {missing.length > 0 ? 'another' : 'a'} Fact</Button>
                : <p className="mt-3 text-xs text-muted-foreground">One can be recorded once a Version is Official.</p>)}
            {open === 'fact' && source && (
                <InPlace as="h3" title="Record a Fact" hint={`From v${source.number}, which is Official. Whoever can open this Document sees it.`} onClose={onClose}>
                    <FactForm key={chosen} document={document} source={source} about={onlyLink(links)} usual={usual.find(({ name }) => name === chosen)} onClose={onClose} />
                </InPlace>
            )}
        </>
    );
}

function pagesHere(fact: Fact, document: string): string[] {
    return fact.sources.filter((source) => source.document === document).map(({ page, number }) => `page ${page} of v${number}`);
}

type Source = NonNullable<DocumentFacts['source']>;

function FactForm({ document, source, about, usual, fact, proposal, onClose }: { document: string; source: Source; about: { to: LinkTo; id: string; name: string } | null; /** What the type usually says and this one records. */ usual?: UsualFact | undefined; /** The one being corrected. */ fact?: Fact; /** What AI proposes and this one records. */ proposal?: FactProposal; onClose: () => void }) {
    const id = useId();
    const { one, many } = useProjectWord();
    const form = useForm<TypedFact>(() => {
        if (fact) return typedOf(fact, document);
        return proposal ? typedFrom(proposal, about) : { ...newFact(about), ...(usual && asUsual(usual)) };
    });
    /** What it says already for some of these days, once the server told. */
    const [question, setQuestion] = useState<string | null>(proposal ? asksAtOnce(proposal.effect) : null);
    const [askedAtOnce] = useState(question);
    const sheet = useRef<HTMLFormElement>(null);
    const toFirstWrong = useFirstWrong(sheet);
    const asked = useRef<HTMLFieldSetElement>(null);
    const { data, errors } = form;

    useEffect(() => sheet.current?.querySelector<HTMLElement>(fact ? 'input' : 'button, input')?.focus(), [fact]);
    useEffect(() => {
        if (question && question !== askedAtOnce) asked.current?.focus();
    }, [question, askedAtOnce]);

    /** Anything else typed may make it another question, so the answer is asked anew. */
    function change(changed: Partial<TypedFact>) {
        setQuestion(null);
        form.setData((now) => ({ ...now, ...changed, earlier: '' }));
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((now) => ({ ...now, earlier: now.earlier || null }) as unknown as TypedFact);
        form.post(fact ? `/documents/${document}/facts/${fact.id}` : `/documents/${document}/facts`, {
            preserveScroll: true,
            onSuccess: onClose,
            onError: (refused) => {
                if (refused.earlier && data.earlier === '') setQuestion(refused.earlier);
                else if (!refused.proposal) toFirstWrong();
            },
        });
    }

    const text = (name: 'name' | 'value' | 'unit', length: number, hinted = false) => (
        <Input id={`${id}-${name}`} value={data[name]} maxLength={length} autoComplete="off" {...wrong(`${id}-${name}`, errors[name], hinted)} onChange={(e) => change({ [name]: e.target.value })} />
    );
    const day = (name: 'from' | 'until' | 'value') => (
        <Input id={`${id}-${name}`} type="date" min="1900-01-01" max="2100-12-31" value={data[name]} {...wrong(`${id}-${name}`, errors[name])} onChange={(e) => change({ [name]: e.target.value })} />
    );

    return (
        <form ref={sheet} onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            {!fact && (
                <>
                    <Field id={`${id}-to`} label="About" error={errors.to}>
                        <Select value={data.to} onValueChange={(to) => change({ to: to as LinkTo, id: '' })}>
                            <SelectTrigger id={`${id}-to`} className="w-full"><SelectValue /></SelectTrigger>
                            <SelectContent>
                                <SelectItem value="contact">A Contact</SelectItem>
                                <SelectItem value="project">A {one}</SelectItem>
                            </SelectContent>
                        </Select>
                    </Field>
                    <Field id={`${id}-id`} label={data.to === 'contact' ? 'Contact' : one} error={errors.id} hint={data.to === 'contact' ? 'Type part of the name.' : 'Type part of the name or code.'}>
                        {data.to === 'contact'
                            ? <ContactPicker key="contact" id={`${id}-id`} contact={about?.to === 'contact' ? about.id : ''} name={about?.to === 'contact' ? about.name : ''} error={errors.id} onChange={(chosen) => change({ id: chosen })} />
                            : <RecordPicker<FoundProject> key="project" id={`${id}-id`} chosen={about?.to === 'project' ? about.id : ''} name={about?.to === 'project' ? about.name : ''} error={errors.id} from="/projects/find" offer={projectChoices} onChange={(chosen) => change({ id: chosen })}
                                none={`Nothing in ${many} has this in its name or code. Add it there first.`} failed={`${many} could not be looked up. Check your connection and type again.`} />}
                    </Field>
                </>
            )}
            <Field id={`${id}-name`} label="What it is" error={errors.name} hint="Such as Monthly rent, Owner or Permit number. Use the same words each time.">{text('name', 100, true)}</Field>
            <Field id={`${id}-kind`} label="Kind of value" error={errors.kind}>
                <Select value={data.kind} onValueChange={(kind) => change({ kind: kind as FactKind, value: '' })}>
                    <SelectTrigger id={`${id}-kind`} className="w-full"><SelectValue /></SelectTrigger>
                    <SelectContent>{KINDS.map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
                </Select>
            </Field>
            {data.kind === 'amount' ? (
                <Field id={`${id}-value`} label="What the Document says" error={errors.value ?? errors.currency}>
                    <AmountInput id={`${id}-value`} label="the amount" value={data.value} currency={data.currency} invalid={!!(errors.value ?? errors.currency)} onValue={(value) => change({ value })} onCurrency={(currency) => change({ currency })} />
                </Field>
            ) : (
                <Field id={`${id}-value`} label="What the Document says" error={errors.value}>{data.kind === 'date' ? day('value') : text('value', 500)}</Field>
            )}
            {data.kind === 'number' && <Field id={`${id}-unit`} label="Unit (optional)" error={errors.unit} hint="Such as sq m or units.">{text('unit', 30, true)}</Field>}
            <Field id={`${id}-from`} label="First day (optional)" error={errors.from}>{day('from')}</Field>
            <Field id={`${id}-until`} label="Last day (optional)" error={errors.until}>{day('until')}</Field>
            <p className="-mt-2 text-xs text-muted-foreground">The days it is true, as the Document says, not the day you record it.</p>
            <Field id={`${id}-page`} label={source.pages ? `Page, from 1 to ${source.pages}` : 'Page'} error={errors.page}>
                <Input id={`${id}-page`} inputMode="numeric" className="w-24 tabular-nums" value={data.page} {...wrong(`${id}-page`, errors.page)} onChange={(e) => change({ page: e.target.value })} />
            </Field>
            {question && (
                <fieldset ref={asked} tabIndex={-1} aria-describedby={`${id}-earlier-note`} className="grid gap-3 rounded-md border border-warn/40 bg-warn-soft p-4 outline-none">
                    <legend className="sr-only">What is right?</legend>
                    <p id={`${id}-earlier-note`} className="text-sm break-words text-foreground">{question}</p>
                    {EARLIER.map(({ value, label, hint }) => (
                        <label key={value} htmlFor={`${id}-${value}`} className="flex items-start gap-2.5 text-sm">
                            <input type="radio" id={`${id}-${value}`} name="earlier" value={value} checked={data.earlier === value} onChange={() => form.setData('earlier', value)} className="mt-0.5 size-4 shrink-0 accent-primary" />
                            <span><span className="font-medium">{label}.</span> {hint}</span>
                        </label>
                    ))}
                    {data.earlier !== '' && <FieldError message={errors.earlier === question ? undefined : errors.earlier} />}
                </fieldset>
            )}
            <FieldError message={errors.proposal} />
            <FormButtons busy={form.processing} disabled={question !== null && data.earlier === ''} submitLabel={fact ? 'Correct Fact' : 'Record Fact'} busyLabel={fact ? 'Correcting…' : 'Recording…'} onClose={onClose} />
        </form>
    );
}

type Change = 'ended' | 'wrong' | 'taken-back';

function ChangeForm({ document, fact, source, onClose }: { document: string; fact: Fact; source: Source | null; onClose: () => void }) {
    const id = useId();
    const [chosen, setChosen] = useState<Change | null>(null);
    const first = useRef<HTMLInputElement>(null);
    useEffect(() => first.current?.focus(), []);
    // What is wrong is corrected from a page that can be read now.
    const offered: { value: Change; label: string }[] = [
        { value: 'ended', label: 'It stopped being true' },
        ...(source ? [{ value: 'wrong' as const, label: 'It was recorded wrong' }] : []),
        { value: 'taken-back', label: 'It should not be here' },
    ];
    return (
        <div className="grid gap-5">
            <fieldset className="grid gap-2.5">
                <legend className="mb-2.5 text-sm font-medium">What happened?</legend>
                {offered.map(({ value, label }, place) => (
                    <label key={value} htmlFor={`${id}-${value}`} className="flex items-center gap-2.5 text-sm">
                        <input ref={place === 0 ? first : undefined} type="radio" id={`${id}-${value}`} name={`${id}-change`} value={value} checked={chosen === value} onChange={() => setChosen(value)} className="size-4 shrink-0 accent-primary" />
                        {label}
                    </label>
                ))}
            </fieldset>
            {chosen === 'ended' && <EndForm document={document} fact={fact} onClose={onClose} />}
            {chosen === 'wrong' && source && <FactForm document={document} source={source} about={null} fact={fact} onClose={onClose} />}
            {chosen === 'taken-back' && <TakeBack document={document} fact={fact} onClose={onClose} />}
            {chosen === null && <div><Button type="button" variant="ghost" className="-ml-3" onClick={onClose}>Cancel</Button></div>}
        </div>
    );
}

function EndForm({ document, fact, onClose }: { document: string; fact: Fact; onClose: () => void }) {
    const id = useId();
    const form = useForm({ until: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/documents/${document}/facts/${fact.id}/end`, { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:max-w-md">
            <Field id={`${id}-until`} label="Last day it was true" error={form.errors.until}>
                <Input id={`${id}-until`} type="date" min="1900-01-01" max="2100-12-31" value={form.data.until} {...wrong(`${id}-until`, form.errors.until)} onChange={(e) => form.setData('until', e.target.value)} />
            </Field>
            <FormButtons busy={form.processing} submitLabel="Record last day" busyLabel="Recording…" onClose={onClose} />
        </form>
    );
}

function TakeBack({ document, fact, onClose }: { document: string; fact: Fact; onClose: () => void }) {
    const [busy, setBusy] = useState(false);
    const [failed, setFailed] = useState(false);

    function take() {
        setFailed(false);
        router.delete(`/documents/${document}/facts/${fact.id}`, {
            preserveScroll: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onSuccess: onClose,
            onError: () => setFailed(true),
        });
    }

    return (
        <div className="grid gap-3">
            <p className="max-w-prose text-sm">Nobody sees it as true any more, and nothing takes its place. Company admins and people who can export can still see that it was recorded.</p>
            {failed && <FieldError message="It could not be taken back. Try again." />}
            <div className="flex flex-wrap gap-2">
                <Button disabled={busy} onClick={take}>{busy ? 'Taking back…' : 'Take back'}</Button>
                <Button variant="ghost" disabled={busy} onClick={onClose}>Cancel</Button>
            </div>
        </div>
    );
}
