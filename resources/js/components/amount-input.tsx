import { Input } from '@/components/ui/input';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { CURRENCIES } from '@/lib/document-types';

/** An amount as typed, with its currency beside it; PHP unless chosen. */
export function AmountInput({
    id,
    label,
    value,
    currency,
    invalid,
    onValue,
    onCurrency,
}: {
    id: string;
    label: string;
    value: string;
    currency: string | undefined;
    invalid: boolean;
    onValue: (value: string) => void;
    onCurrency: (currency: string) => void;
}) {
    return (
        <div className="flex gap-2">
            <Select value={currency || 'PHP'} onValueChange={onCurrency}>
                <SelectTrigger className="w-24" aria-label={`Currency of ${label}`}><SelectValue /></SelectTrigger>
                <SelectContent>
                    {CURRENCIES.map((c) => <SelectItem key={c} value={c}>{c}</SelectItem>)}
                </SelectContent>
            </Select>
            <Input id={id} inputMode="decimal" placeholder="0.00" className="tabular-nums" value={value} aria-invalid={invalid || undefined} onChange={(e) => onValue(e.target.value)} />
        </div>
    );
}
