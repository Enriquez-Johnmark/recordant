// Choosing a Contact by part of its name (W6.2, D-164).
import { RecordPicker } from '@/components/record-picker';
import { choicesOf, type FoundContact } from '@/lib/projects';

type Props = {
    id: string;
    /** The one chosen when the form opened: '' for none. */
    contact: string;
    name: string;
    error: string | undefined;
    onChange: (contact: string) => void;
    /** Said when no Contact has what was typed. */
    none?: string;
};

export function ContactPicker({ id, contact, name, error, onChange, none = 'No Contact has this in its name. Add it on the Contacts page first, or leave this empty.' }: Props) {
    return (
        <RecordPicker<FoundContact> id={id} chosen={contact} name={name} error={error} from="/contacts/find" offer={choicesOf} onChange={onChange}
            none={none}
            failed="The Contacts could not be looked up. Check your connection and type again." />
    );
}
