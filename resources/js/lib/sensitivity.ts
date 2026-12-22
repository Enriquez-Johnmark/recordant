// W2.6 (D-157): sensitivity labels in words, and what the filing panel puts
// in for the person until they choose for themselves.
import type { DocumentType, Sensitivity, SuggestedFolders } from '@/types';

/** The labels, least sensitive first, as the server lists them. */
export const SENSITIVITIES = [
    { value: 'public', label: 'Public' },
    { value: 'internal', label: 'Internal' },
    { value: 'confidential', label: 'Confidential' },
    { value: 'sensitive_personal', label: 'Sensitive personal information' },
] as const satisfies readonly { value: Sensitivity; label: string }[];

export function sensitivityLabel(sensitivity: Sensitivity): string {
    return SENSITIVITIES.find((s) => s.value === sensitivity)?.label ?? sensitivity;
}

/** The issue statuses the settings page offers to start a list with; no preset has one. */
export const COMMON_STATUSES = ['For Information', 'For Approval', 'For Construction', 'As-Built'] as const;

/** The label and Folder on the filing form; '' is none. */
export type Placing = { sensitivity: Sensitivity | ''; folder: string };

/** Which of the two the person has chosen themselves, so nothing changes them. */
export type Chosen = { sensitivity: boolean; folder: boolean };

/**
 * The label and Folder once the Document type is `type`: its default label,
 * unless the person chose one, then that label's Folder.
 */
export function placeForType(now: Placing, chosen: Chosen, type: DocumentType | null, suggested: SuggestedFolders): Placing {
    return placeForLabel(now, chosen, chosen.sensitivity ? now.sensitivity : (type?.default_sensitivity ?? ''), suggested);
}

/** The Folder once the label is `sensitivity`: the one it suggests, unless the person picked one. */
export function placeForLabel(now: Placing, chosen: Chosen, sensitivity: Sensitivity | '', suggested: SuggestedFolders): Placing {
    const folder = sensitivity === '' ? '' : (suggested[sensitivity] ?? '');
    return { sensitivity, folder: chosen.folder ? now.folder : folder };
}
