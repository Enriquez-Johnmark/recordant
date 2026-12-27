// Making a Document from a template (W14.10, D-217): whom it is for, and
// where it is filed. The server makes it, checks it as any other file and
// files it as a Draft.
import { Head, Link, useForm } from '@inertiajs/react';
import { ArrowLeft } from 'lucide-react';
import { type FormEvent, useRef } from 'react';
import { ContactPicker } from '@/components/contact-picker';
import { Field, useFirstWrong, wrong } from '@/components/form-field';
import { useProjectWord } from '@/components/project-parts';
import { RecordPicker } from '@/components/record-picker';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import CompanyLayout from '@/layouts/CompanyLayout';
import { type FoundProject, type LinkTo, type LinkType, projectChoices, typesFor } from '@/lib/links';
import { type Attach, withType } from '@/lib/record-documents';
import { forRecord, onlyType, type Template, written } from '@/lib/templates';

type Named = [id: string, name: string];
type Props = {
    template: Template;
    /** None for someone who can file nowhere. */
    attach: (Attach & { link_types: LinkType[] }) | null;
    contact: Named | null;
    project: Named | null;
};

export default function Show({ template, attach, contact, project }: Props) {
    const back = forRecord('/templates', { contact: contact?.[0] ?? null, project: project?.[0] ?? null });
    return (
        <CompanyLayout>
            <Head title={`From ${template.title}`} />
            <nav aria-label="Templates" className="text-sm">
                <Link href={back} className="inline-flex items-center gap-x-1 rounded-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
                    <ArrowLeft className="size-3.5 shrink-0" aria-hidden /> Templates
                </Link>
            </nav>
            <h1 className="mt-2 text-2xl font-semibold tracking-tight break-words">Make a Document from {template.title}</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                It uses v{template.number}, the Official Version. The template itself stays as it is. <Link href={`/documents/${template.id}`} className="text-primary underline underline-offset-4">Open the template</Link>
            </p>
            {template.unknown.length > 0 && (
                <p className="mt-4 max-w-prose rounded-md border border-warn/25 bg-warn-soft px-4 py-3 text-sm break-words text-warn">
                    {template.unknown.map(written).join(', ')} {template.unknown.length === 1 ? 'is no place we know and stays' : 'are no places we know and stay'} as written. Correct the template, or fill it in Word afterwards.
                </p>
            )}
            <div className="mt-6 rounded-lg border bg-card p-5">
                {attach
                    ? <MakeForm template={template} attach={attach} contact={contact} project={project} />
                    : <p className="max-w-prose text-sm text-muted-foreground">You can’t file in any Folder, so you can’t make a Document. Ask an admin of your company for a Folder to work in.</p>}
            </div>
        </CompanyLayout>
    );
}

function MakeForm({ template, attach, contact, project }: Omit<Props, 'attach'> & { attach: NonNullable<Props['attach']> }) {
    const { one } = useProjectWord();
    const form = useForm({
        name: '',
        contact: contact?.[0] ?? '',
        contact_link_type: onlyType(attach.link_types, 'contact'),
        project: project?.[0] ?? '',
        project_link_type: onlyType(attach.link_types, 'project'),
        document_type: '',
        folder: attach.folders.length === 1 ? (attach.folders[0]?.id ?? '') : '',
    });
    const element = useRef<HTMLFormElement>(null);
    const toFirstWrong = useFirstWrong(element);
    const { data, errors, processing } = form;

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/templates/${template.id}`, { onError: toFirstWrong });
    }

    type Choice = 'contact_link_type' | 'project_link_type' | 'document_type' | 'folder';
    const choice = (name: Choice, label: string, options: { id: string; text: string }[], onChoose: (id: string) => void) => (
        <Field id={`make-${name}`} label={label} error={errors[name]}>
            <Select value={data[name]} onValueChange={onChoose}>
                <SelectTrigger id={`make-${name}`} className="w-full min-w-0" {...wrong(`make-${name}`, errors[name])}><SelectValue placeholder="Choose one" /></SelectTrigger>
                <SelectContent>{options.map(({ id, text }) => <SelectItem key={id} value={id}>{text}</SelectItem>)}</SelectContent>
            </Select>
        </Field>
    );
    const linkType = (to: LinkTo) => {
        const name: Choice = to === 'contact' ? 'contact_link_type' : 'project_link_type';
        return choice(name, `How it belongs to the ${to === 'contact' ? 'Contact' : one}`, typesFor(attach.link_types, to).map(({ id, name: text }) => ({ id, text })), (id) => form.setData(name, id));
    };

    return (
        <form ref={element} onSubmit={submit} noValidate className="grid gap-5 sm:max-w-md">
            {template.asks_contact && (
                <>
                    <Field id="make-contact" label="Contact" error={errors.contact}>
                        <ContactPicker id="make-contact" contact={data.contact} name={contact?.[1] ?? ''} error={errors.contact} onChange={(id) => form.setData('contact', id)} />
                    </Field>
                    {linkType('contact')}
                </>
            )}
            {template.asks_project && (
                <>
                    <Field id="make-project" label={one} error={errors.project}>
                        <RecordPicker<FoundProject> id="make-project" chosen={data.project} name={project?.[1] ?? ''} error={errors.project} from="/projects/find" offer={projectChoices} onChange={(id) => form.setData('project', id)}
                            none={`No ${one} has this in its name or code.`} failed="The list could not be looked up. Check your connection and type again." />
                    </Field>
                    {linkType('project')}
                </>
            )}
            <Field id="make-name" label="Name of the new Document" error={errors.name}>
                <Input id="make-name" maxLength={200} autoComplete="off" value={data.name} {...wrong('make-name', errors.name)} onChange={(event) => form.setData('name', event.target.value)} />
            </Field>
            {choice('document_type', 'Document type', attach.document_types.map(({ id, name }) => ({ id, text: name })), (id) => {
                const { document_type, folder } = withType({ document_type: '', link_type: '', folder: data.folder }, id, attach);
                form.setData({ ...data, document_type, folder });
            })}
            {choice('folder', 'Folder', attach.folders.map(({ id, path }) => ({ id, text: path })), (id) => form.setData('folder', id))}
            <p className="text-xs text-muted-foreground">It is filed as a Draft. What the Contact or {one} has nothing for becomes a line to fill in Word.</p>
            <div><Button type="submit" disabled={processing}>{processing ? 'Making…' : 'Make the Document'}</Button></div>
        </form>
    );
}
