// Choosing what to import (W15.4, D-220): a folder on the computer or ZIP
// files. The browser reads them; nothing is sent yet.
import { FileArchive, FolderOpen } from 'lucide-react';
import { useRef, useState } from 'react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { filesOf, fromFolder, fromZips, type Selection } from '@/lib/imports';

export function ImportSource({ most, chosen, busy = false, onChoose }: { most: number; chosen: boolean; busy?: boolean; onChoose: (selection: Selection) => void }) {
    const folder = useRef<HTMLInputElement>(null);
    const zips = useRef<HTMLInputElement>(null);
    const [reading, setReading] = useState(false);
    const [refused, setRefused] = useState<string | null>(null);

    async function read(files: FileList | null, how: (files: FileList) => Selection | Promise<Selection>) {
        if (!files || files.length === 0) return;
        setReading(true);
        setRefused(null);
        try {
            const selection = await how(files);
            if (selection.files.length === 0) setRefused('There is no file in it.');
            else onChoose(selection);
        } catch (error) {
            setRefused(error instanceof Error ? error.message : 'It could not be read.');
        }
        setReading(false);
        // The same one can be chosen again.
        for (const input of [folder, zips]) if (input.current) input.current.value = '';
    }

    return (
        <div>
            {/* React does not know this one's name. */}
            <input ref={(input) => { folder.current = input; input?.setAttribute('webkitdirectory', ''); }} type="file" multiple hidden aria-label="The folder" data-testid="import-folder" onChange={(e) => void read(e.target.files, fromFolder)} />
            <input ref={zips} type="file" multiple accept=".zip,application/zip" hidden aria-label="The ZIP files" data-testid="import-zip" onChange={(e) => void read(e.target.files, (files) => fromZips(files, most))} />
            <div className="flex flex-wrap gap-2">
                <Button variant={chosen ? 'outline' : 'default'} disabled={reading || busy} onClick={() => folder.current?.click()}><FolderOpen aria-hidden /> {reading ? 'Reading…' : 'Choose a folder'}</Button>
                <Button variant="outline" disabled={reading || busy} onClick={() => zips.current?.click()}><FileArchive aria-hidden /> Choose ZIP files</Button>
            </div>
            {refused && <div className="mt-3"><FieldError message={refused} /></div>}
        </div>
    );
}

/** "240 files in Scans 2024", and what was passed over. */
export function selectionLine({ name, files, passed }: Selection): string {
    const line = `${filesOf(files.length)} in ${name}.`;
    return passed === 0 ? line : `${line} ${filesOf(passed)} that ${passed === 1 ? 'a computer keeps' : 'computers keep'} for ${passed === 1 ? 'itself is' : 'themselves are'} left out.`;
}
