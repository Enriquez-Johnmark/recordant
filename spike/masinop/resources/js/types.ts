export type User = { id: number; name: string; email: string };

export type SharedProps = {
    name: string;
    auth: { user: User | null };
};
