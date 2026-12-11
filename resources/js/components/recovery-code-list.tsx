import { Check, Copy, Download } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Button } from '@/components/ui/button';
import { recoveryCodesText } from '@/lib/recovery-codes';

/** New recovery codes (W1.6, D-144), with ways to keep them. */
export function RecoveryCodeList({ codes }: { codes: string[] }) {
    const [copied, setCopied] = useState(false);

    useEffect(() => {
        if (!copied) return;
        const timer = setTimeout(() => setCopied(false), 2000);
        return () => clearTimeout(timer);
    }, [copied]);

    async function copy() {
        await navigator.clipboard.writeText(recoveryCodesText(codes));
        setCopied(true);
    }

    function download() {
        const url = URL.createObjectURL(new Blob([recoveryCodesText(codes)], { type: 'text/plain' }));
        const link = document.createElement('a');
        link.href = url;
        link.download = 'recordant-recovery-codes.txt';
        link.click();
        URL.revokeObjectURL(url);
    }

    return (
        <div className="space-y-4">
            <ol aria-label="Recovery codes"
                className="grid grid-cols-2 gap-x-4 gap-y-2 rounded-md border bg-muted/40 px-4 py-3 font-mono text-[15px] tabular-nums">
                {codes.map((code) => <li key={code}>{code}</li>)}
            </ol>
            <div className="flex gap-2">
                <Button type="button" variant="outline" className="flex-1" onClick={copy}>
                    {copied ? <Check aria-hidden /> : <Copy aria-hidden />}
                    {copied ? 'Copied' : 'Copy'}
                </Button>
                <Button type="button" variant="outline" className="flex-1" onClick={download}>
                    <Download aria-hidden />
                    Download
                </Button>
            </div>
            <output aria-live="polite" className="sr-only">{copied ? 'Codes copied' : ''}</output>
        </div>
    );
}
