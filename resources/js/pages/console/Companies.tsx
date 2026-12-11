// The staff console (W1.1): a plain working page. Its design comes from the
// design decisions being settled with the owner (impeccable, D-139).
import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { FieldError } from '@/components/field-error';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';
import { formatSize, formatTime } from '@/lib/format';
import type { SharedProps } from '@/types';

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

export default function Companies({ companies }: { companies: Company[] }) {
    const page = usePage<SharedProps>();
    const { auth } = page.props;
    const flash = page.flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;
    const form = useForm({ name: '', legal_name: '', tin: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/console/companies', { onSuccess: () => form.reset() });
    }

    return (
        <div className="mx-auto max-w-6xl space-y-6 p-6">
            <Head title="Staff console" />
            <header className="flex items-center justify-between">
                <h1 className="text-xl font-semibold">Staff console</h1>
                <div className="flex items-center gap-3 text-sm">
                    <span>{auth.user?.name}</span>
                    <Link href="/logout" method="post" as="button" className="underline underline-offset-4">Sign out</Link>
                </div>
            </header>

            {status && (
                <Alert>
                    <AlertDescription>{status}</AlertDescription>
                </Alert>
            )}

            <form onSubmit={submit} className="grid gap-4 sm:grid-cols-4 sm:items-end">
                <div className="space-y-2">
                    <Label htmlFor="name">Name</Label>
                    <Input id="name" required value={form.data.name} onChange={(e) => form.setData('name', e.target.value)} />
                    <FieldError message={form.errors.name} />
                </div>
                <div className="space-y-2">
                    <Label htmlFor="legal_name">Registered name</Label>
                    <Input id="legal_name" required value={form.data.legal_name} onChange={(e) => form.setData('legal_name', e.target.value)} />
                    <FieldError message={form.errors.legal_name} />
                </div>
                <div className="space-y-2">
                    <Label htmlFor="tin">TIN (optional)</Label>
                    <Input id="tin" inputMode="numeric" placeholder="123-456-789-000" value={form.data.tin} onChange={(e) => form.setData('tin', e.target.value)} />
                    <FieldError message={form.errors.tin} />
                </div>
                <Button type="submit" disabled={form.processing}>Create company</Button>
            </form>

            <Table>
                <TableHeader>
                    <TableRow>
                        <TableHead>Company</TableHead>
                        <TableHead>TIN</TableHead>
                        <TableHead className="text-right">People</TableHead>
                        <TableHead className="text-right">Storage</TableHead>
                        <TableHead>Status</TableHead>
                        <TableHead>Created</TableHead>
                        <TableHead />
                    </TableRow>
                </TableHeader>
                <TableBody>
                    {companies.length === 0 && (
                        <TableRow>
                            <TableCell colSpan={7} className="text-muted-foreground">No companies yet. Create the first one above.</TableCell>
                        </TableRow>
                    )}
                    {companies.map((company) => (
                        <TableRow key={company.id}>
                            <TableCell>
                                <div className="font-medium">{company.name}</div>
                                {company.legal_name && <div className="text-muted-foreground">{company.legal_name}</div>}
                            </TableCell>
                            <TableCell className="tabular-nums">{company.tin ?? '—'}</TableCell>
                            <TableCell className="text-right tabular-nums">{company.members}</TableCell>
                            <TableCell className="text-right tabular-nums">{formatSize(company.stored_bytes)}</TableCell>
                            <TableCell>
                                <Badge variant={company.status === 'active' ? 'secondary' : 'destructive'}>
                                    {company.status === 'active' ? 'Active' : 'Suspended'}
                                </Badge>
                            </TableCell>
                            <TableCell>{formatTime(company.created_at)}</TableCell>
                            <TableCell className="text-right">
                                <Button variant="outline" size="sm"
                                    onClick={() => router.post(`/console/companies/${company.id}/${company.status === 'active' ? 'suspend' : 'reactivate'}`)}>
                                    {company.status === 'active' ? 'Suspend' : 'Reactivate'}
                                </Button>
                            </TableCell>
                        </TableRow>
                    ))}
                </TableBody>
            </Table>
        </div>
    );
}
