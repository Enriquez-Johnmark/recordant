import { Upload } from 'lucide-react';
import { useRef } from 'react';
import { UploadRow, useUploadsHere } from '@/components/upload-row';
import { Button } from '@/components/ui/button';
import { startUpload } from '@/lib/uploads';

const HOME = '/inbox';
const CHANGED = ['items', 'waiting', 'selected'];

/**
 * Files for the Inbox. On a phone the button is as wide as the page and opens
 * the phone's own choice of photos, files and camera: we name no kind of
 * file, or an iPhone would turn its photos into another one (D-191).
 */
export function UploadButton() {
    const input = useRef<HTMLInputElement>(null);
    const uploads = useUploadsHere(HOME, CHANGED);

    function start(files: FileList | null) {
        for (const file of files ?? []) startUpload(file, HOME);
        // So that the same file can be chosen again.
        if (input.current) input.current.value = '';
    }

    return (
        <div className="space-y-3">
            <input ref={input} type="file" multiple hidden onChange={(e) => start(e.target.files)} data-testid="upload-input" />
            <Button className="h-12 w-full text-base sm:h-9 sm:w-auto sm:text-sm" onClick={() => input.current?.click()}>
                <Upload aria-hidden /> Upload files
            </Button>
            <div aria-live="polite" className="empty:hidden">
                {uploads.length > 0 && <ul className="max-h-60 divide-y overflow-y-auto rounded-md border">{uploads.map((upload) => <li key={upload.key} className="p-3"><UploadRow upload={upload} /></li>)}</ul>}
            </div>
        </div>
    );
}
