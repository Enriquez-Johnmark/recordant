// The staff console's Companies page (W1.1, D-139, D-140): every company with
// its people and storage, a New company form that opens in place, and
// suspension behind a confirmation, because it locks people out. A company
// with no members gets its first admin invited from its row (W1.4, D-145);
// the row then says until when the link works, never to whom it went.
// Ending a contract asks for confirmation too, and can be undone until the
// company's records are deleted; of a deleted company only the row is left
// (W7.3, D-200).
import { Head, router, useForm, usePage } from '@inertiajs/react';
import { ArrowDown, ArrowUp, ArrowUpDown, Building2, CircleCheck, Plus, Send } from 'lucide-react';
import { type FormEvent, Fragment, useEffect, useMemo, useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogClose,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import ConsoleLayout from '@/layouts/ConsoleLayout';
import { formatCount, formatDate, formatSize, formatTin } from '@/lib/format';
import { cn } from '@/lib/utils';

type Company = {
    id: string;
    name: string;
    legal_name: string | null;
    tin: string | null;
    status: 'active' | 'suspended';
    suspended_at: string | null;
    created_at: string;
    members: number;
    stored_bytes: number;
    /** Scanned pages we read for it, by Manila's months (W4.3). */
    pages_this_month: number;
    pages_last_month: number;
    admin_invited_until: string | null;
    admin_invitation_expired: boolean;
    /** Its contract has ended: until when its people can read its records (W7.3). */
    readable_until: string | null;
    deleted_at: string | null;
};

type SortKey = 'name' | 'members' | 'stored_bytes' | 'pages_this_month' | 'status' | 'created_at';
type Sort = { key: SortKey; direction: 'ascending' | 'descending' };

const columns: { key: SortKey | null; label: string; numeric?: boolean; className?: string }[] = [
    { key: 'name', label: 'Company', className: 'min-w-52' },
    { key: null, label: 'TIN' },
    { key: 'members', label: 'People', numeric: true },
    { key: 'stored_bytes', label: 'Storage', numeric: true },
    { key: 'pages_this_month', label: 'Pages read', numeric: true },
    { key: 'status', label: 'Status' },
    { key: 'created_at', label: 'Since', className: 'hidden md:table-cell' },
];

function compare(a: Company, b: Company, key: SortKey) {
    const x = a[key];
    const y = b[key];
    if (key === 'status') return stateOf(a).localeCompare(stateOf(b), 'en');
    if (typeof x === 'number' && typeof y === 'number') return x - y;
    return String(x).localeCompare(String(y), 'en', { sensitivity: 'base' });
}

type State = 'active' | 'suspended' | 'leaving' | 'deleted';

/** A suspended company that is leaving shows as suspended: its people are shut out. */
function stateOf(company: Company): State {
    if (company.deleted_at) return 'deleted';
    if (company.status === 'suspended') return 'suspended';
    return company.readable_until ? 'leaving' : 'active';
}

function summary(companies: Company[]) {
    const count = `${companies.length} ${companies.length === 1 ? 'company' : 'companies'}`;
    if (companies.length === 0) return 'Each client organisation is a company. None has been created yet.';
    const having = (state: State) => companies.filter((c) => stateOf(c) === state).length;
    if (having('active') === companies.length) return `${count}, all active.`;
    const parts = (['active', 'suspended', 'leaving', 'deleted'] as const)
        .filter((state) => state === 'active' || having(state) > 0)
        .map((state) => `${having(state)} ${state}`);
    return `${count}: ${parts.join(', ')}.`;
}

export default function Companies({ companies }: { companies: Company[] }) {
    const page = usePage();
    const flash = page.flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;

    const form = useForm({ name: '', legal_name: '', tin: '' });
    const [creating, setCreating] = useState(false);
    const nameInput = useRef<HTMLInputElement>(null);
    const hasErrors = Object.keys(form.errors).length > 0;
    const formOpen = creating || hasErrors;

    const [sort, setSort] = useState<Sort>({ key: 'name', direction: 'ascending' });
    const sorted = useMemo(() => {
        const rows = companies.toSorted((a, b) => compare(a, b, sort.key));
        return sort.direction === 'ascending' ? rows : rows.toReversed();
    }, [companies, sort]);

    const [suspending, setSuspending] = useState<Company | null>(null);
    const [ending, setEnding] = useState<Company | null>(null);
    const [inviting, setInviting] = useState<string | null>(null);
    const [correcting, setCorrecting] = useState<string | null>(null);
    const [busy, setBusy] = useState<string | null>(null);

    useEffect(() => {
        if (creating) nameInput.current?.focus();
    }, [creating]);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/console/companies', {
            onSuccess: () => {
                form.reset();
                setCreating(false);
            },
        });
    }

    function cancel() {
        form.reset();
        form.clearErrors();
        setCreating(false);
    }

    // Suspending needs the password typed in the last 10 minutes (W1.9);
    // when it is asked for, the suspend is sent again once it is typed.
    const reentry = useReentry();

    function change(company: Company, action: 'suspend' | 'reactivate' | 'end-contract' | 'continue-contract') {
        setBusy(company.id);
        router.post(`/console/companies/${company.id}/${action}`, {}, {
            preserveScroll: true,
            onError: (errors) => reentry.askIfNeeded(errors, () => change(company, action)),
            onFinish: () => {
                setBusy(null);
                setSuspending(null);
                setEnding(null);
            },
        });
    }

    function invitation(company: Company, action: 'resend' | 'cancel') {
        setBusy(company.id);
        const url = `/console/companies/${company.id}/admin-invitation`;
        const options = {
            preserveScroll: true,
            onError: (errors: Record<string, string>) => reentry.askIfNeeded(errors, () => invitation(company, action)),
            onFinish: () => setBusy(null),
        };
        if (action === 'resend') router.post(`${url}/resend`, {}, options);
        else router.delete(url, options);
    }

    /** The keyboard goes back to the button that opened it. */
    function closeCorrection(id: string) {
        setCorrecting(null);
        document.querySelector<HTMLElement>(`[data-correct="${id}"]`)?.focus();
    }

    function sortBy(key: SortKey) {
        setSort((current) =>
            current.key === key
                ? { key, direction: current.direction === 'ascending' ? 'descending' : 'ascending' }
                : { key, direction: key === 'name' || key === 'status' ? 'ascending' : 'descending' },
        );
    }

    return (
        <ConsoleLayout>
            <Head title="Companies · Staff console" />

            <div className="flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">Companies</h1>
                    <p className="mt-1 text-sm text-muted-foreground">{summary(companies)}</p>
                </div>
                {!formOpen && companies.length > 0 && (
                    <Button onClick={() => setCreating(true)} aria-expanded={false} aria-controls="new-company">
                        <Plus aria-hidden /> New company
                    </Button>
                )}
            </div>

            <output aria-live="polite" className="block">
                {status && (
                    <p className="mt-6 flex items-start gap-2 rounded-md border border-ok/25 bg-ok-soft px-4 py-3 text-sm text-ok">
                        <CircleCheck className="mt-0.5 size-4 shrink-0" aria-hidden />
                        {status}
                    </p>
                )}
            </output>

            {formOpen && (
                <section id="new-company" aria-labelledby="new-company-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
                    <h2 id="new-company-title" className="text-base font-semibold">New company</h2>
                    <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                        It starts with three roles, Admin, Staff and Viewer, and no people yet.
                    </p>
                    <form onSubmit={submit} noValidate className="mt-5 grid gap-x-4 gap-y-5 sm:grid-cols-2 lg:grid-cols-[1fr_1fr_15rem]">
                        <div className="grid content-start gap-1.5">
                            <Label htmlFor="name">Name</Label>
                            <Input id="name" ref={nameInput} autoComplete="off" value={form.data.name}
                                aria-invalid={form.errors.name ? true : undefined} aria-describedby={form.errors.name ? undefined : 'name-hint'}
                                onChange={(e) => form.setData('name', e.target.value)} />
                            {form.errors.name ? <FieldError message={form.errors.name} /> : <p id="name-hint" className="text-xs text-muted-foreground">The name its people know it by.</p>}
                        </div>
                        <div className="grid content-start gap-1.5">
                            <Label htmlFor="legal_name">Registered name</Label>
                            <Input id="legal_name" autoComplete="off" value={form.data.legal_name}
                                aria-invalid={form.errors.legal_name ? true : undefined} aria-describedby={form.errors.legal_name ? undefined : 'legal-name-hint'}
                                onChange={(e) => form.setData('legal_name', e.target.value)} />
                            {form.errors.legal_name ? <FieldError message={form.errors.legal_name} /> : <p id="legal-name-hint" className="text-xs text-muted-foreground">As on its SEC or DTI registration.</p>}
                        </div>
                        <div className="grid content-start gap-1.5">
                            <Label htmlFor="tin">
                                TIN <span className="font-normal text-muted-foreground">(optional)</span>
                            </Label>
                            <Input id="tin" inputMode="numeric" autoComplete="off" className="font-mono" value={form.data.tin}
                                aria-invalid={form.errors.tin ? true : undefined} aria-describedby={form.errors.tin ? undefined : 'tin-hint'}
                                onChange={(e) => form.setData('tin', e.target.value)} />
                            {form.errors.tin ? <FieldError message={form.errors.tin} /> : <p id="tin-hint" className="text-xs text-muted-foreground">9 digits, then the branch code.</p>}
                        </div>
                        <div className="flex gap-2 sm:col-span-2 lg:col-span-3">
                            <Button type="submit" disabled={form.processing}>
                                {form.processing ? 'Creating…' : 'Create company'}
                            </Button>
                            <Button type="button" variant="ghost" onClick={cancel}>Cancel</Button>
                        </div>
                    </form>
                </section>
            )}

            {companies.length === 0 ? (
                !formOpen && <div className="mt-6 flex flex-col items-center rounded-lg border border-dashed border-input/60 bg-card px-6 py-14 text-center">
                    <Building2 className="size-8 text-muted-foreground" aria-hidden />
                    <h2 className="mt-4 text-base font-semibold">No companies yet</h2>
                    <p className="mt-1 max-w-sm text-sm text-muted-foreground">
                        Create the first one. You will need its registered name, and its TIN if you have it.
                    </p>
                    <Button className="mt-6" onClick={() => setCreating(true)} aria-expanded={false} aria-controls="new-company">
                        <Plus aria-hidden /> New company
                    </Button>
                </div>
            ) : (
                <div className="relative mt-6 overflow-x-auto rounded-lg border bg-card">
                    <table className="w-full min-w-[52rem] text-sm">
                        <caption className="sr-only">Companies, sorted by {columns.find((c) => c.key === sort.key)?.label} ({sort.direction})</caption>
                        <thead className="bg-muted text-left">
                            <tr className="border-b">
                                {columns.map((column) => {
                                    const active = column.key !== null && sort.key === column.key;
                                    const Icon = !active ? ArrowUpDown : sort.direction === 'ascending' ? ArrowUp : ArrowDown;
                                    return (
                                        <th key={column.label} scope="col"
                                            aria-sort={active ? sort.direction : undefined}
                                            className={cn('h-10 px-3 font-medium text-muted-foreground', column.numeric && 'text-right', column.className)}>
                                            {column.key === null ? column.label : (
                                                <button type="button" onClick={() => column.key && sortBy(column.key)}
                                                    className={cn('-mx-1.5 inline-flex items-center gap-1 rounded px-1.5 py-1 transition-colors hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring',
                                                        column.numeric && 'flex-row-reverse', active && 'text-foreground')}>
                                                    {column.label}
                                                    <Icon className={cn('size-3.5', !active && 'opacity-50')} aria-hidden />
                                                </button>
                                            )}
                                        </th>
                                    );
                                })}
                                <th scope="col" className="h-10 px-3"><span className="sr-only">Actions</span></th>
                            </tr>
                        </thead>
                        <tbody>
                            {sorted.map((company) => (
                                <Fragment key={company.id}>
                                <tr className={cn('transition-colors hover:bg-muted/50', inviting !== company.id && correcting !== company.id && 'border-b last:border-0')}>
                                    <td className="min-w-52 px-3 py-3">
                                        <div className="font-medium">{company.name}</div>
                                        {company.legal_name && company.legal_name !== company.name && (
                                            <div className="mt-0.5 text-xs text-muted-foreground">{company.legal_name}</div>
                                        )}
                                        {!company.deleted_at && (
                                            <Button variant="link" className="h-auto min-h-6 p-0 text-xs" data-correct={company.id}
                                                onClick={() => { setInviting(null); setCorrecting(correcting === company.id ? null : company.id); }}
                                                aria-expanded={correcting === company.id} aria-controls={correcting === company.id ? `correct-${company.id}` : undefined}>
                                                Correct<span className="sr-only"> the record of {company.name}</span>
                                            </Button>
                                        )}
                                        {company.admin_invited_until && <AdminInvited until={company.admin_invited_until} expired={company.admin_invitation_expired} />}
                                    </td>
                                    <td className="px-3 py-3 font-mono text-[13px] whitespace-nowrap">
                                        {company.tin ? formatTin(company.tin) : <span className="font-sans text-muted-foreground">Not given</span>}
                                    </td>
                                    <td className="px-3 py-3 text-right tabular-nums">{company.members}</td>
                                    <td className="px-3 py-3 text-right whitespace-nowrap tabular-nums">{formatSize(company.stored_bytes)}</td>
                                    <td className="px-3 py-3 text-right whitespace-nowrap tabular-nums">
                                        {formatCount(company.pages_this_month)}
                                        <div className="mt-0.5 text-xs text-muted-foreground">this month, {formatCount(company.pages_last_month)} last</div>
                                    </td>
                                    <td className="px-3 py-3">
                                        <StatusLabel company={company} />
                                    </td>
                                    <td className="hidden px-3 py-3 whitespace-nowrap tabular-nums md:table-cell">{formatDate(company.created_at)}</td>
                                    <td className="px-3 py-3 text-right">
                                        <div className="flex flex-wrap justify-end gap-2">
                                        {company.status === 'active' && company.members === 0 && !company.readable_until && (
                                            company.admin_invited_until ? (
                                                <>
                                                    <Button variant="outline" size="sm" disabled={busy === company.id} onClick={() => invitation(company, 'resend')}>
                                                        Re-send<span className="sr-only"> the admin invitation for {company.name}</span>
                                                    </Button>
                                                    <Button variant="ghost" size="sm" disabled={busy === company.id} onClick={() => invitation(company, 'cancel')}>
                                                        Cancel<span className="sr-only"> the admin invitation for {company.name}</span>
                                                    </Button>
                                                </>
                                            ) : inviting !== company.id && (
                                                <Button variant="outline" size="sm" disabled={busy === company.id} onClick={() => { setCorrecting(null); setInviting(company.id); }}
                                                    aria-expanded={false} aria-controls={`invite-${company.id}`}>
                                                    Invite first admin<span className="sr-only"> of {company.name}</span>
                                                </Button>
                                            )
                                        )}
                                        {company.deleted_at ? null : company.readable_until ? (
                                            <Button variant="outline" size="sm" disabled={busy === company.id} onClick={() => change(company, 'continue-contract')}>
                                                Continue contract<span className="sr-only"> of {company.name}</span>
                                            </Button>
                                        ) : (
                                            <Button variant="outline" size="sm" disabled={busy === company.id} onClick={() => setEnding(company)}>
                                                End contract<span className="sr-only"> of {company.name}</span>
                                            </Button>
                                        )}
                                        {company.deleted_at ? null : company.status === 'active' ? (
                                            <Button variant="outline" size="sm" disabled={busy === company.id} onClick={() => setSuspending(company)}>
                                                Suspend<span className="sr-only"> {company.name}</span>
                                            </Button>
                                        ) : (
                                            <Button variant="outline" size="sm" disabled={busy === company.id} onClick={() => change(company, 'reactivate')}>
                                                {busy === company.id ? 'Reactivating…' : 'Reactivate'}
                                                <span className="sr-only"> {company.name}</span>
                                            </Button>
                                        )}
                                        </div>
                                    </td>
                                </tr>
                                {inviting === company.id && (
                                    <tr className="border-b last:border-0">
                                        <td colSpan={columns.length + 1} className="px-3 pt-1 pb-4">
                                            <InviteAdmin company={company} onClose={() => setInviting(null)} onReentry={reentry.askIfNeeded} />
                                        </td>
                                    </tr>
                                )}
                                {correcting === company.id && (
                                    <tr className="border-b last:border-0">
                                        <td colSpan={columns.length + 1} className="px-3 pt-1 pb-4">
                                            <CorrectRecord company={company} onClose={() => closeCorrection(company.id)} onReentry={reentry.askIfNeeded} />
                                        </td>
                                    </tr>
                                )}
                                </Fragment>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}

            <Dialog open={suspending !== null} onOpenChange={(open) => !open && busy === null && setSuspending(null)}>
                <DialogContent showCloseButton={false}>
                    <DialogHeader>
                        <DialogTitle>Suspend {suspending?.name}?</DialogTitle>
                        <DialogDescription>
                            Its people are signed out at their next step and cannot sign in until you reactivate it. Its records are kept as they are.
                        </DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <DialogClose asChild>
                            <Button variant="outline" disabled={busy !== null}>Keep it active</Button>
                        </DialogClose>
                        <Button variant="destructive" disabled={busy !== null} onClick={() => suspending && change(suspending, 'suspend')}>
                            {busy !== null ? 'Suspending…' : 'Suspend company'}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
            <Dialog open={ending !== null} onOpenChange={(open) => !open && busy === null && setEnding(null)}>
                <DialogContent showCloseButton={false}>
                    <DialogHeader>
                        <DialogTitle>End the contract of {ending?.name}?</DialogTitle>
                        <DialogDescription>
                            For 30 days its people can read and download its records, and change nothing. After that the records are deleted. You can undo this until then.
                        </DialogDescription>
                    </DialogHeader>
                    <DialogFooter>
                        <DialogClose asChild>
                            <Button variant="outline" disabled={busy !== null}>Keep the contract</Button>
                        </DialogClose>
                        <Button variant="destructive" disabled={busy !== null} onClick={() => ending && change(ending, 'end-contract')}>
                            {busy !== null ? 'Ending…' : 'End contract'}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
            {reentry.dialog}
        </ConsoleLayout>
    );
}

/** "Admin invited · works until Dec 19", or that the link expired. */
function AdminInvited({ until, expired }: { until: string; expired: boolean }) {
    return (
        <div className={cn('mt-0.5 text-xs', expired ? 'text-warn' : 'text-muted-foreground')}>
            {expired ? `Admin invitation expired ${formatDate(until)}` : `Admin invited · works until ${formatDate(until)}`}
        </div>
    );
}

/** The first admin's name and address, in place under the company's row. */
function InviteAdmin({ company, onClose, onReentry }: {
    company: Company;
    onClose: () => void;
    onReentry: (errors: Record<string, string>, again: () => void) => boolean;
}) {
    const form = useForm({ name: '', email: '' });
    const nameInput = useRef<HTMLInputElement>(null);

    useEffect(() => {
        nameInput.current?.focus();
    }, []);

    function send() {
        form.post(`/console/companies/${company.id}/admin-invitation`, {
            preserveScroll: true,
            onSuccess: onClose,
            onError: (errors) => onReentry(errors, send),
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        send();
    }

    return (
        <form id={`invite-${company.id}`} onSubmit={submit} noValidate aria-label={`Invite the first admin of ${company.name}`}
            className="grid gap-x-4 gap-y-4 rounded-md bg-muted/60 p-4 text-left sm:grid-cols-2">
            <p className="text-sm sm:col-span-2">
                They get an email with a link to join {company.name} as its Admin. It works once, for 7 days.
            </p>
            <div className="grid content-start gap-1.5">
                <Label htmlFor={`admin-name-${company.id}`}>Name</Label>
                <Input id={`admin-name-${company.id}`} ref={nameInput} autoComplete="off" value={form.data.name}
                    aria-invalid={form.errors.name ? true : undefined}
                    onChange={(e) => form.setData('name', e.target.value)} />
                <FieldError message={form.errors.name} />
            </div>
            <div className="grid content-start gap-1.5">
                <Label htmlFor={`admin-email-${company.id}`}>Email</Label>
                <Input id={`admin-email-${company.id}`} type="email" autoComplete="off" spellCheck={false} value={form.data.email}
                    aria-invalid={form.errors.email ? true : undefined}
                    onChange={(e) => form.setData('email', e.target.value)} />
                <FieldError message={form.errors.email} />
            </div>
            <div className="flex gap-2 sm:col-span-2">
                <Button type="submit" disabled={form.processing}>
                    <Send aria-hidden /> {form.processing ? 'Sending…' : 'Send invitation'}
                </Button>
                <Button type="button" variant="ghost" onClick={onClose}>Cancel</Button>
            </div>
        </form>
    );
}

/** Its name, registered name and TIN, in place under its row (D-264). */
function CorrectRecord({ company, onClose, onReentry }: {
    company: Company;
    onClose: () => void;
    onReentry: (errors: Record<string, string>, again: () => void) => boolean;
}) {
    const form = useForm({ name: company.name, legal_name: company.legal_name ?? '', tin: company.tin ? formatTin(company.tin) : '', reason: '' });
    const first = useRef<HTMLInputElement>(null);
    useEffect(() => first.current?.focus(), []);

    function save() {
        form.post(`/console/companies/${company.id}/correct`, {
            preserveScroll: true,
            onSuccess: onClose,
            onError: (errors) => onReentry(errors, save),
        });
    }

    const fields = [
        { name: 'name', label: 'Name', hint: 'The name its people know it by.' },
        { name: 'legal_name', label: 'Registered name', hint: 'As on its SEC or DTI registration.' },
        { name: 'tin', label: 'TIN (optional)', hint: '9 digits, then the branch code.' },
        { name: 'reason', label: 'Who asked, and why', hint: 'The company’s admins read this in their Activity log.' },
    ] as const;

    return (
        <form id={`correct-${company.id}`} noValidate aria-label={`Correct the record of ${company.name}`}
            onSubmit={(event) => { event.preventDefault(); save(); }}
            className="grid gap-x-4 gap-y-4 rounded-md bg-muted/60 p-4 text-left sm:grid-cols-2">
            {fields.map(({ name, label, hint }) => {
                const id = `correct-${name}-${company.id}`;
                const error = form.errors[name];
                return (
                    <div key={name} className="grid content-start gap-1.5">
                        <Label htmlFor={id}>{label}</Label>
                        <Input id={id} ref={name === 'name' ? first : undefined} autoComplete="off" value={form.data[name]}
                            aria-invalid={error ? true : undefined} aria-describedby={error ? undefined : `${id}-hint`}
                            onChange={(e) => form.setData(name, e.target.value)} />
                        {error ? <FieldError message={error} /> : <p id={`${id}-hint`} className="text-xs text-muted-foreground">{hint}</p>}
                    </div>
                );
            })}
            <div className="flex gap-2 sm:col-span-2">
                <Button type="submit" disabled={form.processing}>{form.processing ? 'Saving…' : 'Save the correction'}</Button>
                <Button type="button" variant="ghost" onClick={onClose}>Cancel</Button>
            </div>
        </form>
    );
}

const states = {
    active: { word: 'Active', pill: 'bg-ok-soft text-ok', dot: 'bg-ok' },
    suspended: { word: 'Suspended', pill: 'bg-warn-soft text-warn', dot: 'bg-warn' },
    leaving: { word: 'Leaving', pill: 'bg-warn-soft text-warn', dot: 'bg-warn' },
    deleted: { word: 'Deleted', pill: 'bg-muted text-muted-foreground', dot: 'bg-muted-foreground' },
} satisfies Record<State, { word: string; pill: string; dot: string }>;

function StatusLabel({ company }: { company: Company }) {
    const state = stateOf(company);
    const { word, pill, dot } = states[state];
    const lines = [
        state === 'suspended' && company.suspended_at && `since ${formatDate(company.suspended_at)}`,
        state === 'deleted' && company.deleted_at && `on ${formatDate(company.deleted_at)}`,
        state !== 'deleted' && company.readable_until && `readable until ${formatDate(company.readable_until)}`,
    ].filter(Boolean);
    return (
        <div>
            <span className={cn('inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-xs font-medium', pill)}>
                <span className={cn('size-1.5 rounded-full', dot)} aria-hidden />
                {word}
            </span>
            {lines.map((line) => (
                <div key={String(line)} className="mt-1 text-xs whitespace-nowrap text-muted-foreground">{line}</div>
            ))}
        </div>
    );
}
