// Choosing what to put on legal hold (W11.2, D-235): a Folder, a Contact or a
// Project. A Document is put on hold from its own page.
import { ContactPicker } from '@/components/contact-picker';
import { Field } from '@/components/form-field';
import { useProjectWord } from '@/components/project-parts';
import { RecordPicker } from '@/components/record-picker';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import type { ChosenThing, HeldThing } from '@/lib/holds';
import { type FoundProject, projectChoices } from '@/lib/links';

export type FolderToHold = { id: string; name: string };

export function ThingFields({ id, chosen, folders, error, onChange }: { id: string; chosen: ChosenThing; folders: FolderToHold[]; error: string | undefined; onChange: (chosen: ChosenThing) => void }) {
    const { one, many } = useProjectWord();
    const label = chosen.what === 'folder' ? 'Folder' : chosen.what === 'contact' ? 'Contact' : one;
    return (
        <div className="grid grid-cols-1 gap-5 sm:grid-cols-[12rem_minmax(0,1fr)]">
            <Field id={`${id}-what`} label="What to keep" error={undefined}>
                <Select value={chosen.what} onValueChange={(what) => onChange({ what: what as HeldThing, id: '' })}>
                    <SelectTrigger id={`${id}-what`} className="w-full"><SelectValue /></SelectTrigger>
                    <SelectContent>
                        <SelectItem value="folder">A Folder</SelectItem>
                        <SelectItem value="contact">All of one Contact</SelectItem>
                        <SelectItem value="project">All of one {one}</SelectItem>
                    </SelectContent>
                </Select>
            </Field>
            <Field id={`${id}-id`} label={label} error={error} hint={chosen.what === 'folder' ? 'With every Folder inside it.' : chosen.what === 'contact' ? 'Type part of the name.' : 'Type part of the name or code.'}>
                {chosen.what === 'folder' ? (
                    <Select value={chosen.id} onValueChange={(folder) => onChange({ what: 'folder', id: folder })}>
                        <SelectTrigger id={`${id}-id`} className="w-full" aria-invalid={error ? true : undefined} aria-describedby={`${id}-id-note`}><SelectValue placeholder="Choose a Folder" /></SelectTrigger>
                        <SelectContent>{folders.map((folder) => <SelectItem key={folder.id} value={folder.id}>{folder.name}</SelectItem>)}</SelectContent>
                    </Select>
                ) : chosen.what === 'contact' ? (
                    <ContactPicker key="contact" id={`${id}-id`} contact="" name="" error={error} none="No Contact has this in its name." onChange={(contact) => onChange({ what: 'contact', id: contact })} />
                ) : (
                    <RecordPicker<FoundProject> key="project" id={`${id}-id`} chosen="" name="" error={error} from="/projects/find" offer={projectChoices} onChange={(project) => onChange({ what: 'project', id: project })}
                        none={`Nothing in ${many} has this in its name or code.`} failed={`${many} could not be looked up. Check your connection and type again.`} />
                )}
            </Field>
        </div>
    );
}
