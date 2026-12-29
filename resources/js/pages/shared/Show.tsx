// What whoever has a share link sees (W12.1, D-248), without an account. One
// that opens nothing says the same whatever the reason, and one with a
// password says nothing of what is behind it.
import { Head, useForm, usePage } from '@inertiajs/react';
import { Download } from 'lucide-react';
import { type FormEvent, useRef } from 'react';
import { Field, wrong } from '@/components/form-field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { VersionPreview } from '@/components/version-preview';
import AuthLayout from '@/layouts/AuthLayout';
import { formatSize, formatTime } from '@/lib/format';
import type { Shared } from '@/lib/sharing';

type Props = { state: 'gone' | 'password' | 'open'; shared: Shared | null };

export default function Show({ state, shared }: Props) {
    // The link itself: its file, its pages and its password are under it.
    const link = usePage().url.split('?')[0] ?? '';

    if (state === 'password') {
        return (
            <AuthLayout title="This link has a password" description="Whoever sent you the link has the password too. Ask them for it.">
                <Head title="Shared with you" />
                <Password link={link} />
            </AuthLayout>
        );
    }
    if (!shared) {
        return (
            <AuthLayout title="This link opens nothing" description="It may have ended, or be incomplete.">
                <Head title="Shared with you" />
                <p className="text-sm">Check that you have the whole address. If you do, ask whoever sent it for a new link.</p>
            </AuthLayout>
        );
    }
    return <Open link={link} shared={shared} />;
}

function Open({ link, shared }: { link: string; shared: Shared }) {
    const { company, by, title, name, size, media_type, until, download, preview } = shared;
    // Nothing here is for a file nobody could check: those are not shared.
    const file = { name, media_type, preview, checked: null, unchecked: null, unlock: null };
    return (
        <div className="flex min-h-screen flex-col bg-background">
            <Head title={title} />
            <header className="bg-shell">
                <div className="mx-auto max-w-6xl px-4 py-4 sm:px-6">
                    <span className="text-[15px] font-semibold tracking-tight text-white">Recordant</span>
                </div>
            </header>
            <main className="mx-auto w-full max-w-4xl flex-1 px-4 py-8 sm:px-6 sm:py-10">
                <p className="text-sm break-words text-muted-foreground">{by} of {company} shared this with you.</p>
                <div className="mt-1 flex flex-wrap items-start justify-between gap-x-6 gap-y-4">
                    <div className="min-w-0">
                        <h1 className="text-2xl font-semibold tracking-tight break-words">{title}</h1>
                        <p className="mt-1 text-sm break-words">{name} <span className="whitespace-nowrap text-muted-foreground tabular-nums">{formatSize(size)}</span></p>
                    </div>
                    {download && (
                        <Button asChild>
                            {/* The browser saves what comes and stays on the page. */}
                            <a href={`${link}/download`}><Download aria-hidden /> Download</a>
                        </Button>
                    )}
                </div>
                {download && media_type === 'text/csv' && (
                    <p className="mt-2 text-xs text-muted-foreground">A CSV file can hold formulas that run when a spreadsheet opens it. Open it only if you trust who sent it.</p>
                )}
                <div className="mt-6"><VersionPreview pages={`${link}/pages`} reload="shared" canDownload={download} name={title} file={file} /></div>
                <p className="mt-6 max-w-prose text-xs text-muted-foreground">
                    This link works until {formatTime(until)}, unless it is ended before. {company} can see when it was opened{download && ' and the file downloaded'}, from which internet address and with which browser.
                </p>
            </main>
        </div>
    );
}

function Password({ link }: { link: string }) {
    const form = useForm({ password: '' });
    const input = useRef<HTMLInputElement>(null);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(link, {
            onError: () => {
                form.reset('password');
                input.current?.focus();
            },
        });
    }

    return (
        <form onSubmit={submit} noValidate className="grid gap-4">
            <Field id="link-password" label="Password" error={form.errors.password}>
                <Input id="link-password" ref={input} type="password" autoComplete="off" value={form.data.password} {...wrong('link-password', form.errors.password)} onChange={(e) => form.setData('password', e.target.value)} />
            </Field>
            <Button type="submit" className="w-full" disabled={form.processing}>{form.processing ? 'Opening…' : 'Open'}</Button>
        </form>
    );
}
