// The Export page (W9.6, D-212): an admin who may export has every record of
// the company put in one file, and downloads it. Asking and downloading each
// ask for the password when it was not typed in the last 10 minutes (W1.9).
import { Head, router } from '@inertiajs/react';
import { Download } from 'lucide-react';
import { useEffect, useState } from 'react';
import { FlashStatus } from '@/components/flash-status';
import { useReentry } from '@/components/reentry-dialog';
import { SettingsTabs } from '@/components/settings-tabs';
import { Button } from '@/components/ui/button';
import CompanyLayout from '@/layouts/CompanyLayout';
import { useAsking } from '@/lib/asking';
import { type CompanyExport, inTheWorks, whatBecame } from '@/lib/company-export';
import { formatTime, formatSize } from '@/lib/format';

export default function Index({ exports, stored_bytes, days }: { exports: CompanyExport[]; stored_bytes: number; days: number }) {
    const reentry = useReentry();
    const [busy, setBusy] = useState(false);
    const [refusal, setRefusal] = useState<string | null>(null);
    const working = exports.some(inTheWorks);
    const { start, stop } = useAsking(5000, ['exports']);
    useEffect(() => {
        if (working) start();
        return stop;
    }, [working, start, stop]);

    function send(address: string, then?: () => void) {
        setRefusal(null);
        router.post(address, {}, {
            preserveScroll: true,
            preserveState: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onSuccess: () => then?.(),
            onError: (errors) => {
                if (!reentry.askIfNeeded(errors, () => send(address, then))) setRefusal(errors.export ?? null);
            },
        });
    }

    // The browser fetches it as any other download, however large it is.
    const fetchIt = (id: string) => send(`/company-export/${id}/open`, () => window.location.assign(`/company-export/${id}/download`));

    return (
        <CompanyLayout>
            <Head title="Export" />
            <h1 className="text-2xl font-semibold tracking-tight">Company settings</h1>
            <p className="mt-1 text-sm text-muted-foreground">Everything the company keeps in Recordant, in one file.</p>
            <SettingsTabs current="/company-export" />
            <FlashStatus />

            <section aria-labelledby="make-title" className="mt-6 rounded-lg border bg-card p-5 sm:p-6">
                <h2 id="make-title" className="text-base font-semibold">Export every record</h2>
                <div className="mt-2 grid max-w-prose gap-2 text-sm text-muted-foreground">
                    <p>
                        A ZIP file with every file as it was uploaded, and lists of all Documents, Folders, Contacts, people and settings, and the Activity log. It opens without Recordant.
                    </p>
                    <p>
                        It holds everything, also what is in Trash and in Confidential folders you can't open. So the other admins, and everyone who manages a Confidential folder, get an email that you asked for it.
                    </p>
                    <p>
                        Your stored files take {formatSize(stored_bytes)}, and the export about as much. We email you when it is ready. Only you can download it, for {days} days.
                    </p>
                </div>
                <Button className="mt-5" disabled={busy || working} onClick={() => send('/company-export')}>
                    {working ? 'Making the export…' : 'Make an export'}
                </Button>
                {refusal && <p role="alert" className="mt-3 max-w-prose text-sm text-destructive">{refusal}</p>}
            </section>

            <section aria-labelledby="made-title" className="mt-6 rounded-lg border bg-card">
                <h2 id="made-title" className="p-5 text-base font-semibold sm:p-6">Exports</h2>
                {exports.length === 0 ? (
                    <p className="border-t p-5 text-sm text-muted-foreground sm:p-6">Nobody has made one here yet.</p>
                ) : (
                    <ul className="divide-y border-t">
                        {exports.map((one) => (
                            <li key={one.id} className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 px-5 py-4 sm:px-6">
                                <div className="min-w-0 max-w-prose text-sm">
                                    <p className="font-medium">{formatTime(one.asked_at)}, by {one.mine ? 'you' : one.by}</p>
                                    <p className="mt-0.5 text-muted-foreground" role={inTheWorks(one) ? 'status' : undefined}>{whatBecame(one)}</p>
                                </div>
                                {one.state === 'ready' && one.mine && (
                                    <Button variant="outline" disabled={busy} onClick={() => fetchIt(one.id)}>
                                        <Download aria-hidden />Download
                                    </Button>
                                )}
                            </li>
                        ))}
                    </ul>
                )}
            </section>
            {reentry.dialog}
        </CompanyLayout>
    );
}
