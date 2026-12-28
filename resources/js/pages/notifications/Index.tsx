// The Notifications page (W10.5, D-228): what others did with the Documents
// the person took part in, what they are asked for (W10.3, D-231) and which of their days came near (W10.2, D-229), of
// those they can open now. Opening it is reading
// it, so there is nothing to tick off; "New" stays until the next visit. The
// empty page says the same whether there is nothing or nothing they may see
// (D-056).
import { Head, Link, useForm, usePage } from '@inertiajs/react';
import { CircleCheck } from 'lucide-react';
import type { FormEvent } from 'react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import CompanyLayout from '@/layouts/CompanyLayout';
import { EMAILS, type Emails, happened, type Notification } from '@/lib/notifications';

/** `today`: the day it is in Manila. */
type Props = { items: Notification[]; emails: Emails; today: string };

export default function Index({ items, emails, today }: Props) {
    const flash = usePage().flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;

    return (
        <CompanyLayout>
            <Head title="Notifications" />
            <h1 className="text-2xl font-semibold tracking-tight">Notifications</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">What others did with Documents you sent, filed or added a Version to, when those expire or are to be reviewed, and what you are asked for. Kept for 90 days.</p>

            <output aria-live="polite" className="block">
                {status && (
                    <p className="mt-6 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok">
                        <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden />
                        {status}
                    </p>
                )}
            </output>

            {items.length === 0 ? (
                <section className="mt-6 max-w-3xl rounded-lg border bg-card p-6">
                    <h2 className="text-base font-semibold">Nothing to tell you</h2>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        When someone files a Document you sent, or adds, withdraws or marks a Version of one you took part in, it is listed here. So is one that expires soon, and one someone asks you for.
                    </p>
                </section>
            ) : (
                <ol className="mt-6 max-w-3xl divide-y rounded-lg border bg-card">
                    {items.map((item) => (
                        <li key={item.id} className="px-5 py-3.5">
                            <div className="flex items-start justify-between gap-3">
                                <Link href={item.document ? `/documents/${item.document}` : '/requests'} className="min-w-0 text-sm font-medium break-words underline-offset-4 hover:underline">{item.title}</Link>
                                {item.new && <Badge>New</Badge>}
                            </div>
                            <p className="mt-0.5 text-sm break-words text-muted-foreground">{happened(item, today)}</p>
                        </li>
                    ))}
                </ol>
            )}

            <EmailChoice emails={emails} />
        </CompanyLayout>
    );
}

function EmailChoice({ emails }: { emails: Emails }) {
    const form = useForm({ emails });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/notifications/emails');
    }

    return (
        <section aria-labelledby="emails" className="mt-6 max-w-3xl rounded-lg border bg-card p-5 sm:p-6">
            <h2 id="emails" className="text-base font-semibold">Emails</h2>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                An email says how many new notifications there are and never names a Document. What you have seen here is in no email.
            </p>
            <form onSubmit={submit} className="mt-4">
                <fieldset className="grid gap-3">
                    <legend className="sr-only">When to email you</legend>
                    {EMAILS.map(({ value, label, meaning }) => (
                        <div key={value} className="text-sm">
                            <label htmlFor={`emails-${value}`} className="flex items-center gap-3 font-medium">
                                <input type="radio" id={`emails-${value}`} name="emails" value={value} checked={form.data.emails === value} onChange={() => form.setData('emails', value)} aria-describedby={`emails-${value}-meaning`} className="size-4 accent-primary" />
                                {label}
                            </label>
                            <p id={`emails-${value}-meaning`} className="pl-7 text-muted-foreground">{meaning}</p>
                        </div>
                    ))}
                </fieldset>
                <Button type="submit" className="mt-5" disabled={form.processing}>{form.processing ? 'Saving…' : 'Save'}</Button>
            </form>
        </section>
    );
}
