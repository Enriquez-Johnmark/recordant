import { X } from 'lucide-react';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { CURRENCIES } from '@/lib/document-types';
import type { TypeField } from '@/types';

/**
 * The fields of the chosen Document type, each optional (W2.3, D-153).
 * Values are kept as typed, by field id; an amount's currency beside it.
 */
export function TypeFields({
    fields,
    details,
    currencies,
    errors,
    onDetail,
    onCurrency,
}: {
    fields: TypeField[];
    details: Record<string, string>;
    currencies: Record<string, string>;
    errors: Record<string, string | undefined>;
    onDetail: (id: string, value: string) => void;
    onCurrency: (id: string, value: string) => void;
}) {
    return (
        <div className="grid grid-cols-2 gap-3">
            {fields.map((field) => {
                const id = `detail-${field.id}`;
                const value = details[field.id] ?? '';
                const error = errors[`details.${field.id}`];
                const wide = field.kind === 'text' || field.kind === 'amount' || field.kind === 'choice';
                return (
                    <div key={field.id} className={wide ? 'col-span-2 space-y-2' : 'space-y-2'}>
                        <Label htmlFor={id} id={`${id}-label`}>{field.label}</Label>
                        {field.kind === 'text' && (
                            <Input id={id} value={value} maxLength={500} aria-invalid={!!error || undefined} onChange={(e) => onDetail(field.id, e.target.value)} />
                        )}
                        {field.kind === 'number' && (
                            <Input id={id} inputMode="decimal" value={value} aria-invalid={!!error || undefined} onChange={(e) => onDetail(field.id, e.target.value)} />
                        )}
                        {field.kind === 'date' && (
                            <Input id={id} type="date" value={value} aria-invalid={!!error || undefined} onChange={(e) => onDetail(field.id, e.target.value)} />
                        )}
                        {field.kind === 'amount' && (
                            <div className="flex gap-2">
                                <Select value={currencies[field.id] || 'PHP'} onValueChange={(v) => onCurrency(field.id, v)}>
                                    <SelectTrigger className="w-24" aria-label={`Currency of ${field.label}`}><SelectValue /></SelectTrigger>
                                    <SelectContent>
                                        {CURRENCIES.map((c) => <SelectItem key={c} value={c}>{c}</SelectItem>)}
                                    </SelectContent>
                                </Select>
                                <Input id={id} inputMode="decimal" placeholder="0.00" className="tabular-nums" value={value} aria-invalid={!!error || undefined} onChange={(e) => onDetail(field.id, e.target.value)} />
                            </div>
                        )}
                        {field.kind === 'choice' && (
                            <div className="flex gap-2">
                                <Select value={value} onValueChange={(v) => onDetail(field.id, v)}>
                                    <SelectTrigger id={id} className="w-full" aria-invalid={!!error || undefined}><SelectValue placeholder="Choose" /></SelectTrigger>
                                    <SelectContent>
                                        {field.options.map((o) => <SelectItem key={o} value={o}>{o}</SelectItem>)}
                                    </SelectContent>
                                </Select>
                                {value !== '' && (
                                    <Button type="button" variant="ghost" size="icon" aria-label={`Clear ${field.label}`} onClick={() => onDetail(field.id, '')}>
                                        <X />
                                    </Button>
                                )}
                            </div>
                        )}
                        {field.kind === 'yes_no' && (
                            <ToggleGroup type="single" variant="outline" aria-labelledby={`${id}-label`} value={value} onValueChange={(v) => onDetail(field.id, v)}>
                                <ToggleGroupItem id={id} value="yes" className="px-4">Yes</ToggleGroupItem>
                                <ToggleGroupItem value="no" className="px-4">No</ToggleGroupItem>
                            </ToggleGroup>
                        )}
                        <FieldError message={error} />
                    </div>
                );
            })}
        </div>
    );
}
