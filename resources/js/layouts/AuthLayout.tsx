import { usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';

export default function AuthLayout({ title, description, children }: { title: string; description: string; children: ReactNode }) {
    // A notice from the last step, such as "we've emailed a link" (W1.3).
    const flash = usePage().flash as { status?: unknown } | undefined;
    const status = typeof flash?.status === 'string' ? flash.status : null;

    return (
        <main className="flex min-h-screen items-center justify-center bg-muted p-6">
            <div className="w-full max-w-sm space-y-6">
                <div className="text-center text-xl font-semibold tracking-tight">Recordant</div>
                {status && (
                    <Alert>
                        <AlertDescription>{status}</AlertDescription>
                    </Alert>
                )}
                <Card>
                    <CardHeader>
                        <CardTitle>{title}</CardTitle>
                        <CardDescription>{description}</CardDescription>
                    </CardHeader>
                    <CardContent>{children}</CardContent>
                </Card>
            </div>
        </main>
    );
}
