// The comments on a Document's page (W10.6, D-230), for whoever contributes to
// it; nobody else gets them or learns that there are any. Typing @ offers the
// people of the company, by the arrow keys too.
import { router, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, type KeyboardEvent, useId, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { EntryTime } from '@/components/entry-words';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import { type Asked, askedAt, type Comment, type Comments, LONGEST, mentioned, offered, type Person, pieces, withMention } from '@/lib/comments';
import { whoName } from '@/lib/document-page';

export function DocumentComments({ document: about, panel }: { document: string; panel: Comments }) {
    const { comments, more, people } = panel;
    const [busy, setBusy] = useState(false);
    const list = useRef<HTMLOListElement>(null);
    const flash = usePage().flash as { commented?: unknown } | undefined;
    const said = typeof flash?.commented === 'string' ? flash.commented : null;

    function showEarlier() {
        router.get(`/documents/${about}`, { comments: more }, {
            only: ['comments'],
            preserveState: true,
            preserveScroll: true,
            replace: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            // The button may be gone, so focus goes to the first one shown.
            onSuccess: () => list.current?.querySelector<HTMLElement>('li')?.focus(),
        });
    }

    return (
        <section aria-labelledby="comments-title" className="min-w-0 rounded-lg border bg-card">
            <div className="p-5 pb-4">
                <h2 id="comments-title" className="text-base font-semibold">Comments</h2>
                <p className="mt-1 max-w-prose text-sm text-muted-foreground">For whoever can add a Version to this Document. People with View don’t see them.</p>
            </div>
            {more !== null && (
                <div className="border-t px-5 py-3">
                    <Button variant="outline" size="sm" disabled={busy} onClick={showEarlier}>{busy ? 'Loading…' : 'Show earlier comments'}</Button>
                </div>
            )}
            {comments.length > 0 && (
                <ol ref={list} className="divide-y border-t">
                    {comments.map((comment) => <Item key={comment.id} about={about} comment={comment} />)}
                </ol>
            )}
            <div className="border-t p-5">
                <output aria-live="polite" className="block text-sm not-empty:mb-4">{said}</output>
                <Write about={about} people={people} />
            </div>
        </section>
    );
}

function Item({ about, comment }: { about: string; comment: Comment }) {
    const { id, by, at, says, mentions, can_delete } = comment;
    const [asking, setAsking] = useState(false);
    const [busy, setBusy] = useState(false);
    const [refusal, setRefusal] = useState<string | null>(null);
    const item = useRef<HTMLLIElement>(null);
    const who = whoName(by);

    function remove() {
        router.delete(`/documents/${about}/comments/${id}`, {
            preserveScroll: true,
            preserveState: true,
            onStart: () => { setBusy(true); setRefusal(null); },
            onFinish: () => setBusy(false),
            onError: (errors) => setRefusal(errors.comment ?? 'It was not deleted. Try again.'),
            onSuccess: () => {
                setAsking(false);
                item.current?.focus();
            },
        });
    }

    return (
        <li ref={item} tabIndex={-1} className="px-5 py-4 text-sm outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:ring-inset">
            <div className="flex items-start justify-between gap-3">
                <p className="min-w-0 break-words"><span className="font-medium">{who}</span> <span className="text-xs text-muted-foreground tabular-nums"><EntryTime at={at} /></span></p>
                {can_delete && !asking && <Button variant="ghost" size="sm" className="-mt-1.5 -mr-2 shrink-0" aria-label={`Delete the comment by ${who}`} onClick={() => setAsking(true)}>Delete</Button>}
            </div>
            {says === null
                ? <p className="mt-1 text-muted-foreground italic">Comment deleted</p>
                : (
                    <p className="mt-1 max-w-prose break-words whitespace-pre-wrap">
                        {pieces(says, mentions).map((piece, place) => (
                            // The pieces of one text never change.
                            piece.mention ? <span key={place} className="font-medium text-primary">{piece.text}</span> : <span key={place}>{piece.text}</span>
                        ))}
                    </p>
                )}
            {asking && (
                <fieldset ref={toTheQuestion} tabIndex={-1} aria-label="Delete this comment?" className="mt-3 grid gap-3 outline-none">
                    <p className="max-w-prose"><span className="font-medium">Delete this comment?</span> What it says is gone for good. That there was one stays.</p>
                    <div className="flex flex-wrap gap-2">
                        <Button variant="destructive" size="sm" disabled={busy} onClick={remove}>{busy ? 'Deleting…' : 'Delete comment'}</Button>
                        <Button variant="ghost" size="sm" disabled={busy} onClick={() => setAsking(false)}>Cancel</Button>
                    </div>
                    {refusal && <p role="alert" className="text-destructive">{refusal}</p>}
                </fieldset>
            )}
        </li>
    );
}

/** The button that asked is gone, so the focus goes to what it opened. */
const toTheQuestion = (question: HTMLElement | null) => question?.focus();

function Write({ about, people }: { about: string; people: Person[] }) {
    const id = useId();
    const form = useForm({ comment: '' });
    const field = useRef<HTMLTextAreaElement>(null);
    const list = useRef<HTMLUListElement>(null);
    const [asked, setAsked] = useState<Asked | null>(null);
    const [chosen, setChosen] = useState<number[]>([]);
    const text = form.data.comment;
    const offers = asked ? offered(people, asked.name) : [];
    const [first] = offers;

    /** What is being asked for where the caret is now. */
    function look(box: HTMLTextAreaElement) {
        setAsked(box.selectionStart === box.selectionEnd ? askedAt(box.value, box.selectionStart) : null);
    }

    function choose(person: Person) {
        const box = field.current;
        if (!asked || !box) return;
        const now = withMention(text, asked, box.selectionStart, person.name);
        // At once: what is typed next must come after the name.
        flushSync(() => {
            form.setData('comment', now.text);
            setChosen([...chosen, person.id]);
            setAsked(null);
        });
        box.focus();
        box.setSelectionRange(now.caret, now.caret);
    }

    /** Up and down through the box and the names under it; Enter takes the first, or the one it is on. */
    function onKeyDown(event: KeyboardEvent) {
        if (!first) return;
        const steps = [field.current, ...(list.current?.querySelectorAll('button') ?? [])];
        const here = steps.findIndex((step) => step === event.target);
        if (event.key === 'ArrowDown') steps[(here + 1) % steps.length]?.focus();
        else if (event.key === 'ArrowUp') steps.at(here - 1)?.focus();
        else if (event.key === 'Enter' && here === 0) choose(first);
        else if (event.key === 'Escape') {
            field.current?.focus();
            setAsked(null);
        } else return;
        event.preventDefault();
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({ ...data, mentions: mentioned(data.comment, people, chosen) }));
        form.post(`/documents/${about}/comments`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => {
                form.reset();
                setChosen([]);
                setAsked(null);
            },
        });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-3">
            <div className="grid gap-1.5">
                <Label htmlFor={`${id}-comment`}>Add a comment</Label>
                <div className="relative"
                    onBlur={(event) => {
                        if (!event.currentTarget.contains(event.relatedTarget)) setAsked(null);
                    }}>
                    <Textarea id={`${id}-comment`} ref={field} maxLength={LONGEST} value={text} autoComplete="off"
                        aria-invalid={form.errors.comment ? true : undefined} aria-describedby={`${id}-hint`}
                        onChange={(event) => {
                            form.setData('comment', event.target.value);
                            look(event.target);
                        }}
                        onClick={(event) => look(event.currentTarget)}
                        onKeyDown={onKeyDown} />
                    {first && (
                        <ul ref={list} aria-label="People to mention" className="absolute top-full left-0 z-10 mt-1 w-full max-w-sm rounded-md border bg-popover p-1 text-sm text-popover-foreground shadow-md">
                            {offers.map((person) => (
                                <li key={person.id}>
                                    {/* A click leaves the focus in the box, so that the list stays until it is done. */}
                                    <button type="button" onMouseDown={(event) => event.preventDefault()} onClick={() => choose(person)} onKeyDown={onKeyDown}
                                        className={`w-full cursor-pointer rounded-sm px-2 py-2 text-left break-words outline-none hover:bg-accent focus-visible:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset ${person === first ? 'bg-accent/60' : ''}`}>
                                        {person.name}{person.email && <span className="text-muted-foreground"> · {person.email}</span>}
                                    </button>
                                </li>
                            ))}
                        </ul>
                    )}
                </div>
                <div id={`${id}-hint`}>
                    {form.errors.comment ? <FieldError message={form.errors.comment} /> : <p className="text-xs text-muted-foreground">Type @ to mention someone. It gives nobody access.</p>}
                </div>
                <output aria-live="polite" className="sr-only">{first && `${offers.length} ${offers.length === 1 ? 'person' : 'people'} to mention. Enter takes ${first.name}, the down arrow goes to the list.`}</output>
            </div>
            <div><Button type="submit" disabled={form.processing || text.trim() === ''}>{form.processing ? 'Adding…' : 'Add comment'}</Button></div>
        </form>
    );
}
