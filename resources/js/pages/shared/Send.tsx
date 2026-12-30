// Where someone outside sends files through an upload link (W12.3, D-254),
// without an account. One that takes nothing says the same whatever the
// reason, and nothing here says what became of a file.
import { Head, router, usePage } from '@inertiajs/react';
import { Check, Upload } from 'lucide-react';
import { useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { UploadRow, useUploadsHere } from '@/components/upload-row';
import AuthLayout from '@/layouts/AuthLayout';
import { formatTime } from '@/lib/format';
import { type Asked, moreOf } from '@/lib/upload-links';
import { startUpload } from '@/lib/uploads';

const CHANGED = ['link', 'state'];

type Props = { state: 'gone' | 'done' | 'open'; link: Asked | null };

export default function Send({ state, link }: Props) {
    const at = usePage().url.split('?')[0] ?? '';
    if (link) return <Open at={at} link={link} />;
    const [title, description, next] = state === 'done'
        ? ['Sent', 'Your files arrived. This link is used up now.', 'You can close this page. If you forgot something, ask whoever sent you the link for a new one.']
        : ['This link opens nothing', 'It may have been used, or have ended, or be incomplete.', 'Check that you have the whole address. If you do, ask whoever sent it for a new link.'];
    return (
        <AuthLayout title={title} description={description}>
            <Head title={title} />
            <p className="text-sm">{next}</p>
        </AuthLayout>
    );
}

function Open({ at, link }: { at: string; link: Asked }) {
    const { company, by, needed, left, megabytes, until, sent } = link;
    // One the server names already is shown as it says, and not a second time.
    const uploads = useUploadsHere(at, CHANGED).filter((upload) => !sent.some((one) => one.id === upload.id));
    const input = useRef<HTMLInputElement>(null);
    const [refused, setRefused] = useState<string | null>(null);
    const [busy, setBusy] = useState(false);
    // One that failed is no longer counted, and one that is not begun yet is
    // not counted by the server.
    const waiting = uploads.filter((upload) => !upload.id && upload.state !== 'failed').length;
    const room = Math.max(0, left - waiting);
    const moving = uploads.some((upload) => upload.state !== 'failed');

    function send(files: FileList | null) {
        const chosen = [...(files ?? [])];
        // So that the same file can be chosen again.
        if (input.current) input.current.value = '';
        const large = chosen.filter((file) => file.size > megabytes * 1024 * 1024);
        const fit = chosen.filter((file) => !large.includes(file));
        const said = [];
        if (large.length > 0) said.push(`Too large, at most ${megabytes} MB: ${large.map((file) => file.name).join(', ')}.`);
        if (fit.length > room) {
            if (room === 0) said.push('No more files fit.');
            else said.push(room === 1 ? 'Only 1 more file fits, so only the first one is sent.' : `Only ${room} more files fit, so only the first ${room} are sent.`);
        }
        setRefused(said.length > 0 ? said.join(' ') : null);
        for (const file of fit.slice(0, room)) startUpload(file, at, { url: `${at}/files`, base: `${at}/uploads` });
    }

    const finish = () => router.post(`${at}/finish`, {}, { onStart: () => setBusy(true), onFinish: () => setBusy(false) });

    return (
        <div className="flex min-h-screen flex-col bg-background">
            <Head title={`Send files to ${company}`} />
            <header className="bg-shell">
                <div className="mx-auto max-w-6xl px-4 py-4 sm:px-6">
                    <span className="text-[15px] font-semibold tracking-tight text-white">Recordant</span>
                </div>
            </header>
            <main className="mx-auto w-full max-w-xl flex-1 px-4 py-8 sm:px-6 sm:py-12">
                <h1 className="text-2xl font-semibold tracking-tight break-words">Send files to {company}</h1>
                <p className="mt-1 break-words text-muted-foreground">{by} asks you for:</p>
                <p className="mt-3 text-base font-medium break-words">{needed}</p>

                <div className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
                    {/* We name no kind of file, or a phone would turn its photos into another one (D-191). */}
                    <input ref={input} type="file" multiple={room > 1} hidden onChange={(e) => send(e.target.files)} data-testid="send-files" />
                    <Button disabled={room === 0} onClick={() => input.current?.click()}><Upload aria-hidden /> {room === 1 ? 'Choose a file' : 'Choose files'}</Button>
                    <p className="mt-3 text-sm text-muted-foreground">
                        {room === 0 ? 'No more files fit in this link.' : `${moreOf(room, sent.length > 0 || uploads.length > 0)}, up to ${megabytes} MB each. Pictures from your phone are fine.`}
                    </p>
                    {refused && <p role="alert" className="mt-3 text-sm break-words text-destructive">{refused}</p>}
                    <div aria-live="polite" className="empty:hidden">
                        {(sent.length > 0 || uploads.length > 0) && (
                            <ul aria-label="Your files" className="mt-5 divide-y border-t">
                                {sent.map(({ id, name }) => (
                                    <li key={id} className="flex items-start justify-between gap-4 py-3 text-sm">
                                        <span className="min-w-0 break-words">{name}</span>
                                        <span className="flex shrink-0 items-center gap-1 text-ok"><Check className="size-4" aria-hidden /> Sent</span>
                                    </li>
                                ))}
                                {uploads.map((upload) => <li key={upload.key} className="py-3"><UploadRow upload={upload} /></li>)}
                            </ul>
                        )}
                    </div>
                </div>

                {sent.length > 0 && (
                    <div className="mt-6">
                        <Button variant={room === 0 ? 'default' : 'outline'} disabled={busy || moving} onClick={finish}>{busy ? 'Finishing…' : 'I’m done'}</Button>
                        <p className="mt-2 text-sm text-muted-foreground">Then the link is used up, and nobody can send through it any more.</p>
                    </div>
                )}
                <p className="mt-8 max-w-prose text-xs text-muted-foreground">
                    This link works until {formatTime(until)}, and only in the browser that sends the first file. {company} gets your files, and keeps when you sent them. You can’t take one back here: ask {by}.
                </p>
            </main>
        </div>
    );
}
