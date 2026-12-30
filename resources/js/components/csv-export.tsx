// Taking a list away as a CSV: the Activity page (W5.4) and Reports (W10.7).
// The server asks for the password again and logs it before it gives the file.
import { CircleAlert, CircleCheck, Download } from 'lucide-react';
import { useState } from 'react';
import { useReentry } from '@/components/reentry-dialog';
import { Button } from '@/components/ui/button';
import { exportRefusal, fileName } from '@/lib/activity';
import { answered } from '@/lib/answers';
import { companyHeaders } from '@/lib/company';
import { save } from '@/lib/save';
import { firstErrors, xsrfToken } from '@/lib/webauthn';

/** The button for a file of everything a page lists, and what became of it. */
export function CsvExport({ url, label = 'Export as CSV', onDone }: { url: string; label?: string; onDone?: () => void }) {
    const reentry = useReentry();
    const [busy, setBusy] = useState(false);
    const [result, setResult] = useState<{ made: boolean; says: string } | null>(null);

    async function make() {
        setBusy(true);
        setResult(null);
        try {
            const answer = await fetch(url, {
                method: 'POST',
                credentials: 'same-origin',
                headers: { Accept: 'application/json', 'X-XSRF-TOKEN': xsrfToken(), ...companyHeaders() },
            });
            if (answer.ok) {
                save(await answer.blob(), fileName(answer.headers.get('content-disposition')));
                setResult({ made: true, says: 'Exported. The Activity log keeps a record of this export.' });
                onDone?.();
                return;
            }
            const detail: unknown = answered(await answer.json().catch(() => null));
            const errors = firstErrors(detail);
            if (!reentry.askIfNeeded(errors, () => void make())) setResult({ made: false, says: exportRefusal(answer.status, detail, errors) });
        } catch {
            setResult({ made: false, says: exportRefusal(0, null, {}) });
        } finally {
            setBusy(false);
        }
    }

    const Icon = result?.made ? CircleCheck : CircleAlert;
    return (
        <>
            <Button type="button" variant="outline" disabled={busy} onClick={() => void make()}>
                <Download aria-hidden /> {busy ? 'Exporting…' : label}
            </Button>
            <output aria-live="polite" className={result ? 'block w-full' : 'sr-only'}>
                {result && (
                    <p className={`flex items-start gap-2 rounded-md border px-4 py-3 text-sm ${result.made ? 'border-ok/25 bg-ok-soft text-ok' : 'border-destructive/25 bg-danger-soft text-destructive'}`}>
                        <Icon className="mt-0.5 size-4 shrink-0" aria-hidden />{result.says}
                    </p>
                )}
            </output>
            {reentry.dialog}
        </>
    );
}
