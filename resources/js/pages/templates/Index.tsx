// The templates someone can use, and how to make one (W14.10, D-217).
import { Head, Link } from '@inertiajs/react';
import { useProjectWord } from '@/components/project-parts';
import CompanyLayout from '@/layouts/CompanyLayout';
import { asksFor, filledWith, forRecord, type Template, written } from '@/lib/templates';

type Props = {
    templates: Template[];
    places: string[];
    /** Whom it is for, when they came from that page. */
    contact: string | null;
    project: string | null;
};

export default function Index({ templates, places, contact, project }: Props) {
    const { one } = useProjectWord();
    return (
        <CompanyLayout>
            <Head title="Templates" />
            <h1 className="text-2xl font-semibold tracking-tight">Templates</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">A letter or contract that is written once, and filled for each Contact or {one}.</p>

            <section aria-labelledby="yours-title" className="mt-8 rounded-lg border bg-card">
                <div className="p-5">
                    <h2 id="yours-title" className="text-base font-semibold">Make a Document from</h2>
                    {templates.length === 0 && <p className="mt-1 max-w-prose text-sm text-muted-foreground">No template yet that you can open. Make one as described below, or ask whoever keeps your company’s forms.</p>}
                </div>
                {templates.length > 0 && (
                    <ul className="divide-y border-t">
                        {templates.map((template) => (
                            <li key={template.id} className="px-5 py-3 text-sm">
                                <Link href={forRecord(`/templates/${template.id}`, { contact, project })} className="rounded-sm font-medium break-words text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring">{template.title}</Link>
                                <p className="mt-0.5 break-words text-muted-foreground">{asksFor(template, one)} · in {template.folder}</p>
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            <section aria-labelledby="how-title" className="mt-6 grid gap-x-8 gap-y-3 rounded-lg border bg-card p-5 text-sm md:grid-cols-[13rem_minmax(0,1fr)]">
                <h2 id="how-title" className="text-base font-semibold">Make a template</h2>
                <div className="min-w-0">
                    <ol className="max-w-prose list-decimal space-y-1.5 pl-5">
                        <li>Write the letter in Word. Where a name or an address goes, type its place from the list below, with the brackets.</li>
                        <li>Save it as a Word document (.docx) and upload it to a Folder. Whoever can open that Folder can use the template.</li>
                        <li>Mark it Official. It is on this page a few minutes later, once its text was read.</li>
                    </ol>
                    <dl className="mt-5 grid max-w-prose gap-x-6 gap-y-1.5 sm:grid-cols-[auto_minmax(0,1fr)]">
                        {places.map((place) => (
                            <div key={place} className="contents">
                                <dt><code className="text-[0.8125rem] break-all">{written(place)}</code></dt>
                                <dd className="mb-2 text-muted-foreground sm:mb-0">{filledWith(place, one)}</dd>
                            </div>
                        ))}
                    </dl>
                </div>
            </section>
        </CompanyLayout>
    );
}
