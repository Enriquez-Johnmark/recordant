import { FieldError } from '@/components/field-error';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';

/** One date of a Document's standard details (W2.5, D-156). */
export function DateDetail({ id, label, hint, value, error, onChange }: {
    id: string;
    label: string;
    hint?: string | undefined;
    value: string;
    error: string | undefined;
    onChange: (value: string) => void;
}) {
    return (
        <div className="space-y-2">
            <Label htmlFor={id}>{label}</Label>
            <Input id={id} type="date" min="1900-01-01" max="2100-12-31" value={value} aria-invalid={!!error || undefined}
                aria-describedby={hint && !error ? `${id}-hint` : undefined} onChange={(e) => onChange(e.target.value)} />
            {hint && !error && <p id={`${id}-hint`} className="text-xs text-muted-foreground">{hint}</p>}
            <FieldError message={error} />
        </div>
    );
}
