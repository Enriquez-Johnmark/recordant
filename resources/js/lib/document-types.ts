// W2.3 (D-153): finding a Document type by its name or one of its aliases,
// as the filing panel's type picker does.
import type { DocumentType } from '@/types';

/** The currencies an amount field offers, PHP first (D-153). */
export const CURRENCIES = ['PHP', 'USD', 'EUR', 'JPY', 'SGD', 'HKD', 'CNY', 'AUD', 'GBP'] as const;

/**
 * The type whose name or alias is exactly `text`, whatever the capitals and
 * spaces at either end: "or" is Payment Receipt. A name wins over an alias.
 */
export function resolveType(types: DocumentType[], text: string): DocumentType | null {
    const q = text.trim().toLowerCase();
    if (q === '') {
        return null;
    }
    return (
        types.find((t) => t.name.toLowerCase() === q) ??
        types.find((t) => t.aliases.some((a) => a.toLowerCase() === q)) ??
        null
    );
}

/** What the picker's list shows beside a name: its aliases, if any. */
export function aliasLabel(type: DocumentType): string {
    return type.aliases.length > 0 ? `Also: ${type.aliases.join(', ')}` : '';
}
