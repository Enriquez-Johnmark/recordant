// Legal holds on a Document's page, for an admin alone (W11.2, D-235).
import { Link, router } from '@inertiajs/react';
import { useState } from 'react';
import { Field } from '@/components/form-field';
import { Button } from '@/components/ui/button';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { type DocumentHolds as Holds, holdNames } from '@/lib/holds';

export function DocumentHolds({ document, holds }: { document: string; holds: Holds }) {
    const { on, others } = holds;
    const [hold, setHold] = useState('');
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState<string>();

    const add = () => router.post(`/legal-holds/${hold}/items`, { what: 'document', id: document }, {
        preserveScroll: true,
        onStart: () => { setBusy(true); setProblem(undefined); },
        onFinish: () => setBusy(false),
        onSuccess: () => setHold(''),
        onError: (errors) => setProblem(errors.id ?? 'It was not put on hold. Try again.'),
    });

    return (
        <>
            <p className="mt-1 text-sm break-words text-muted-foreground">
                {on.length > 0
                    ? <>On hold for <span className="text-foreground">{holdNames(on)}</span>. It can’t be deleted for good until {on.length === 1 ? 'that is' : 'those are'} <Link href="/legal-holds" className="text-foreground underline underline-offset-4">released</Link>.</>
                    : 'On none. Only admins see this.'}
            </p>
            {others.length > 0 && (
                <div className="mt-4 grid gap-3">
                    <Field id="document-hold" label="Put it on a hold" error={problem}>
                        <Select value={hold} onValueChange={setHold}>
                            <SelectTrigger id="document-hold" className="w-full" aria-invalid={problem ? true : undefined} aria-describedby={problem ? 'document-hold-note' : undefined}><SelectValue placeholder="Choose a hold" /></SelectTrigger>
                            <SelectContent>{others.map((one) => <SelectItem key={one.id} value={one.id}>{one.name}</SelectItem>)}</SelectContent>
                        </Select>
                    </Field>
                    {hold !== '' && <Button variant="outline" size="sm" className="w-fit" disabled={busy} onClick={add}>{busy ? 'Putting on hold…' : 'Put on hold'}</Button>}
                </div>
            )}
            <Button asChild variant="link" size="sm" className="mt-3 h-auto p-0"><Link href={`/legal-holds?document=${document}`}>Place a new hold on it</Link></Button>
        </>
    );
}
