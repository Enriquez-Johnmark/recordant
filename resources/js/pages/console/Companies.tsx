// The staff console's Companies page (W1.1, D-139, D-140): every company with
// its people and storage, a New company form that opens in place, and
// suspension behind a confirmation, because it locks people out.
import { Head, router, useForm, usePage } from '@inertiajs/react';
import { ArrowDown, ArrowUp, ArrowUpDown, Building2, CircleCheck, Plus } from 'lucide-react';
import { type FormEvent, useEffect, useMemo, useRef, useState } from 'react';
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
import { formatDate, formatSize, formatTin } from '@/lib/format';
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
};

type SortKey = 'name' | 'members' | 'stored_bytes' | 'status' | 'created_at';
type Sort = { key: SortKey; direction: 'ascending' | 'descending' };

const columns: { key: SortKey | null; label: string; numeric?: boolean; className?: string }[] = [
    { key: 'name', label: 'Company', className: 'min-w-52' },
    { key: null, label: 'TIN' },
    { key: 'members', label: 'People', numeric: true },
    { key: 'stored_bytes', label: 'Storage', numeric: true },
    { key: 'status', label: 'Status' },
    { key: 'created_at', label: 'Since', className: 'hidden md:table-cell' },
];

function compare(a: Company, b: Company, key: SortKey) {
    const x = a[key];
    const y = b[key];
    if (typeof x === 'number' && typeof y === 'number') return x - y;
    return String(x).localeCompare(String(y), 'en', { sensitivity: 'base' });
}

function summary(companies: Company[]) {
    const suspended = companies.filter((c) => c.status === 'suspended').length;
    const count = `${companies.length} ${companies.length === 1 ? 'company' : 'companies'}`;
    if (companies.length === 0) return 'Each client organisation is a company. None has been created yet.';
    if (suspended === 0) return `${count}, all active.`;
    return `${count}: ${companies.length - suspended} active, ${suspended} suspended.`;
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

    function change(company: Company, action: 'suspend' | 'reactivate') {
        setBusy(company.id);
        router.post(`/console/companies/${company.id}/${action}`, {}, {
            preserveScroll: true,
            onError: (errors) => reentry.askIfNeeded(errors, () => change(company, action)),
            onFinish: () => {
                setBusy(null);
                setSuspending(null);
            },
        });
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
                    <Button className="mt-6" onClick={() => setCreating(true)} aria-controls="new-company">
                        <Plus aria-hidden /> New company
                    </Button>
                </div>
            ) : (
                <div className="relative mt-6 overflow-x-auto rounded-lg border bg-card">
                    <table className="w-full min-w-[44rem] text-sm">
                        <caption className="sr-only">Companies, sorted by {columns.find((c) => c.key === sort.key)?.label} ({sort.direction})</caption>
                        <thead className="bg-muted text-left">
                            <tr className="border-b">
                                {columns.map((column) => {
                                    const active = column.key !== null && sort.key === column.key;
                                    const Icon = !active ? ArrowUpDown : sort.direction === 'ascending' ? ArrowUp : ArrowDown;
                                    return (
                                        <th key={column.label} scope="col"
                                            aria-sort={active ? sort.direction : undefined}
                                            className={cn('h-10 px-4 font-medium text-muted-foreground', column.numeric && 'text-right', column.className)}>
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
                                <th scope="col" className="h-10 px-4"><span className="sr-only">Actions</span></th>
                            </tr>
                        </thead>
                        <tbody>
                            {sorted.map((company) => (
                                <tr key={company.id} className="border-b transition-colors last:border-0 hover:bg-muted/50">
                                    <td className="min-w-52 px-4 py-3">
                                        <div className="font-medium">{company.name}</div>
                                        {company.legal_name && company.legal_name !== company.name && (
                                            <div className="mt-0.5 text-xs text-muted-foreground">{company.legal_name}</div>
                                        )}
                                    </td>
                                    <td className="px-4 py-3 font-mono text-[13px] whitespace-nowrap">
                                        {company.tin ? formatTin(company.tin) : <span className="font-sans text-muted-foreground">Not given</span>}
                                    </td>
                                    <td className="px-4 py-3 text-right tabular-nums">{company.members}</td>
                                    <td className="px-4 py-3 text-right whitespace-nowrap tabular-nums">{formatSize(company.stored_bytes)}</td>
                                    <td className="px-4 py-3">
                                        <StatusLabel company={company} />
                                    </td>
                                    <td className="hidden px-4 py-3 whitespace-nowrap tabular-nums md:table-cell">{formatDate(company.created_at)}</td>
                                    <td className="px-4 py-3 text-right">
                                        {company.status === 'active' ? (
                                            <Button variant="outline" size="sm" disabled={busy === company.id} onClick={() => setSuspending(company)}>
                                                Suspend<span className="sr-only"> {company.name}</span>
                                            </Button>
                                        ) : (
                                            <Button variant="outline" size="sm" disabled={busy === company.id} onClick={() => change(company, 'reactivate')}>
                                                {busy === company.id ? 'Reactivating…' : 'Reactivate'}
                                                <span className="sr-only"> {company.name}</span>
                                            </Button>
                                        )}
                                    </td>
                                </tr>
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
            {reentry.dialog}
        </ConsoleLayout>
    );
}

function StatusLabel({ company }: { company: Company }) {
    const active = company.status === 'active';
    return (
        <div>
            <span className={cn('inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-xs font-medium',
                active ? 'bg-ok-soft text-ok' : 'bg-warn-soft text-warn')}>
                <span className={cn('size-1.5 rounded-full', active ? 'bg-ok' : 'bg-warn')} aria-hidden />
                {active ? 'Active' : 'Suspended'}
            </span>
            {!active && company.suspended_at && (
                <div className="mt-1 text-xs whitespace-nowrap text-muted-foreground">since {formatDate(company.suspended_at)}</div>
            )}
        </div>
    );
}
