// The AI help page (W14.1, D-259), one of the company's settings: what is
// sent to AI, to whom and how long it may stay there, whether it is on, and
// what it used of the month's limit. Admins only.
import { Head, useForm } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { useReentry } from '@/components/reentry-dialog';
import { SettingsTabs } from '@/components/settings-tabs';
import { StatusLabel } from '@/components/status-label';
import { Button } from '@/components/ui/button';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatCents, formatCount, formatMonth } from '@/lib/format';

const PAGE = '/ai-help';
const card = 'mt-6 rounded-lg border bg-card';

type Row = { month: string; feature: 'details' | 'facts'; requests: number; cents: number };
type Overview = { on: boolean; limit_cents: number; used_cents: number; reached: boolean; rows: Row[] };

export default function Index({ overview }: { overview: Overview }) {
    const { on, limit_cents, used_cents, reached, rows } = overview;
    return (
        <CompanyLayout>
            <Head title="AI help" />
            <h1 className="text-2xl font-semibold tracking-tight">Company settings</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                AI can read a Document and propose what to fill in: its details, and the Facts it says. It only proposes. Nothing is saved until a person confirms it.
            </p>
            <SettingsTabs current={PAGE} />
            <FlashStatus />
            <Switch on={on} />

            <section aria-labelledby="used-title" className={card}>
                <div className="p-5 sm:p-6">
                    <h2 id="used-title" className="text-base font-semibold">What it used</h2>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        The company can use AI for up to {formatCents(limit_cents)} a month. This month {formatCents(used_cents)} is used. At the limit nothing more is sent until the next month, and every admin gets an email.
                    </p>
                    {reached && <p className="mt-3 max-w-prose text-sm font-medium">The limit for this month is reached. Nothing more is sent to AI until the 1st of next month.</p>}
                </div>
                {rows.length === 0
                    ? <p className="border-t p-5 text-sm text-muted-foreground sm:p-6">Nothing was sent to AI yet.</p>
                    : <Used rows={rows} />}
            </section>
        </CompanyLayout>
    );
}

function Switch({ on }: { on: boolean }) {
    const form = useForm({});
    const reentry = useReentry();

    function send() {
        form.transform(() => ({ on: !on }));
        form.post(PAGE, { preserveScroll: true, onError: (errors) => reentry.askIfNeeded(errors, send) });
    }

    return (
        <section aria-labelledby="switch-title" className={`${card} p-5 sm:p-6`}>
            <div className="flex flex-wrap items-center gap-2">
                <h2 id="switch-title" className="text-base font-semibold">What is sent, and to whom</h2>
                <StatusLabel tone={on ? 'ok' : 'neutral'}>{on ? 'On' : 'Off'}</StatusLabel>
            </div>
            <dl className="mt-4 grid max-w-3xl gap-x-6 gap-y-4 text-sm sm:grid-cols-[10rem_1fr]">
                <Told label="What">The text of a Document’s pages: when someone asks for it, and when a Version becomes Official whose Document type has a list of usual Facts. Never the file itself.</Told>
                <Told label="From which">Only Documents that whoever asks, or makes the Version Official, can open at that moment. Never one in a Confidential folder.</Told>
                <Told label="To whom">Anthropic, a company in the United States that runs the AI. So the text leaves the Philippines.</Told>
                <Told label="How long">
                    Anthropic says that it deletes what it was sent and what it answered within 30 days. It says that it may keep it longer, for example for up to 2 years when something is flagged as misuse, or when the law requires it. It also says that by default it does not train its models on it, and we agree to nothing else.
                </Told>
                <Told label="What is written down">Each time, the Activity log says for whom it was sent, from which Document and how many pages. It never says what is on them.</Told>
            </dl>
            <Button variant={on ? 'outline' : 'default'} className="mt-6" disabled={form.processing} onClick={send}>{on ? 'Turn AI help off' : 'Turn AI help on'}</Button>
            <p className="mt-2 max-w-prose text-sm text-muted-foreground">
                {on ? 'If you turn it off, nothing more is sent, from that moment on.' : 'It is for the whole company, and you can turn it off at any time.'}
            </p>
            {reentry.dialog}
        </section>
    );
}

function Told({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div className="contents">
            <dt className="font-medium max-sm:-mb-3">{label}</dt>
            <dd className="max-w-prose text-muted-foreground">{children}</dd>
        </div>
    );
}

function Used({ rows }: { rows: Row[] }) {
    return (
        <table className="w-full text-sm">
            <thead>
                <tr className="border-y bg-muted text-xs text-muted-foreground">
                    <th scope="col" className="px-5 py-2.5 text-left font-medium sm:px-6">Month</th>
                    <th scope="col" className="px-2 py-2.5 text-left font-medium">For</th>
                    <th scope="col" className="px-2 py-2.5 text-right font-medium">Times</th>
                    <th scope="col" className="px-5 py-2.5 text-right font-medium sm:px-6">Cost</th>
                </tr>
            </thead>
            <tbody className="divide-y">
                {rows.map(({ month, feature, requests, cents }) => (
                    <tr key={`${month} ${feature}`}>
                        <th scope="row" className="px-5 py-2.5 text-left font-medium sm:px-6">{formatMonth(month)}</th>
                        <td className="px-2 py-2.5">{feature === 'facts' ? 'Facts' : 'Details'}</td>
                        <td className="px-2 py-2.5 text-right tabular-nums">{formatCount(requests)}</td>
                        <td className="px-5 py-2.5 text-right tabular-nums sm:px-6">{formatCents(cents)}</td>
                    </tr>
                ))}
            </tbody>
        </table>
    );
}
