import { Head, usePage } from '@inertiajs/react';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import type { SharedProps } from '@/types';

export default function Welcome() {
    const { name } = usePage<SharedProps>().props;

    return (
        <>
            <Head title="Welcome" />
            <main className="flex min-h-screen items-center justify-center bg-muted p-6">
                <Card className="w-full max-w-md">
                    <CardHeader>
                        <CardTitle className="text-2xl">{name}</CardTitle>
                        <CardDescription>Document management for paper-heavy organisations.</CardDescription>
                    </CardHeader>
                    <CardContent>
                        <Button asChild className="w-full">
                            <a href="/login">Sign in</a>
                        </Button>
                    </CardContent>
                </Card>
            </main>
        </>
    );
}
