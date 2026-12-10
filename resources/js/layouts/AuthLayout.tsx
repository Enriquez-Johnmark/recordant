import type { ReactNode } from 'react';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';

export default function AuthLayout({ title, description, children }: { title: string; description: string; children: ReactNode }) {
    return (
        <main className="flex min-h-screen items-center justify-center bg-muted p-6">
            <div className="w-full max-w-sm space-y-6">
                <div className="text-center text-xl font-semibold tracking-tight">Recordant</div>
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
