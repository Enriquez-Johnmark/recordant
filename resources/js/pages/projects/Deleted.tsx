// Deleted Projects (W6.2, D-164), for company admins: the latest first.
// Restoring one works at once, unless another took its code meanwhile: then
// the row asks for another.
import { Head, Link, useForm } from '@inertiajs/react';
import { ArrowLeft } from 'lucide-react';
import { type FormEvent, useEffect, useRef } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { Field, wrong } from '@/components/form-field';
import { useProjectWord } from '@/components/project-parts';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import CompanyLayout from '@/layouts/CompanyLayout';
import { formatDate } from '@/lib/format';

type DeletedProject = { id: string; name: string; code: string | null; contact: string | null; at: string; by: string | null };

export default function Deleted({ projects }: { projects: DeletedProject[] }) {
    const { many } = useProjectWord();
    return (
        <CompanyLayout>
            <Head title={`Deleted ${many}`} />
            <Link href="/projects" className="inline-flex items-center gap-x-1 rounded-sm text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
                <ArrowLeft className="size-3.5 shrink-0" aria-hidden /><span className="sr-only">Back to </span>{many}
            </Link>
            <h1 className="mt-2 text-2xl font-semibold tracking-tight break-words">Deleted {many}</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">They are in no other list. Restoring one puts it back as it was.</p>
            <FlashStatus />
            {projects.length === 0 ? (
                <section className="mt-8 max-w-prose rounded-lg border bg-card p-6">
                    <h2 className="text-base font-semibold">No deleted {many}</h2>
                    <p className="mt-1 text-sm text-muted-foreground">What you delete from its page is listed here.</p>
                </section>
            ) : (
                <ul aria-label={`Deleted ${many}`} className="mt-8 divide-y rounded-lg border bg-card">
                    {projects.map((project) => <Row key={project.id} project={project} />)}
                </ul>
            )}
        </CompanyLayout>
    );
}

function Row({ project }: { project: DeletedProject }) {
    const form = useForm({ another_code: false, code: '' });
    const input = useRef<HTMLInputElement>(null);
    const id = `code-${project.id}`;
    const { another_code: asking } = form.data;

    useEffect(() => {
        if (asking) input.current?.focus();
    }, [asking]);

    function restore(event: FormEvent) {
        event.preventDefault();
        form.post(`/projects/${project.id}/restore`, { preserveScroll: true, onError: (errors) => { if (errors.code) form.setData('another_code', true); } });
    }

    return (
        <li className="px-5 py-4 text-sm sm:px-6">
            <form onSubmit={restore} noValidate className="grid grid-cols-[minmax(0,1fr)_auto] items-start gap-x-6 gap-y-3">
                <div className="min-w-0">
                    <p className="font-medium break-words">{project.name}</p>
                    {(project.code ?? project.contact) && <p className="mt-0.5 break-words text-muted-foreground">{[project.code, project.contact].filter(Boolean).join(' · ')}</p>}
                    <p className="mt-0.5 text-xs text-muted-foreground tabular-nums">Deleted {formatDate(project.at)} by {project.by ?? 'someone who has left'}</p>
                </div>
                <Button type="submit" variant="outline" size="sm" disabled={form.processing} aria-label={`Restore ${project.name}`}>{form.processing ? 'Restoring…' : 'Restore'}</Button>
                {asking && (
                    <div className="col-span-2 max-w-sm">
                        <Field id={id} label="Another code" hint="Leave it empty to restore it without one." error={form.errors.code}>
                            <Input id={id} ref={input} maxLength={40} autoComplete="off" value={form.data.code} {...wrong(id, form.errors.code, true)} onChange={(e) => form.setData('code', e.target.value)} />
                        </Field>
                    </div>
                )}
            </form>
        </li>
    );
}
