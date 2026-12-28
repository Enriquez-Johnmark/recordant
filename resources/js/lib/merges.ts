// What the server sends of duplicates that were merged (W14.13, D-225).
export type MergedRecord = {
    id: string;
    name: string;
    /** When, in UTC, and by whom; none when they have left the company. */
    at: string;
    by: string | null;
    /** What is recorded of it, which is not copied. */
    details: { label: string; value: string }[];
};
