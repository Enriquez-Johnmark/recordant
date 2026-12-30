import '../css/app.css';
import { createInertiaApp, http, router } from '@inertiajs/react';
import type { ComponentType } from 'react';
import { createRoot } from 'react-dom/client';
import { Toaster } from '@/components/ui/sonner';
import { answered, answeredBody } from '@/lib/answers';
import { stopAskingWhenLeft } from '@/lib/asking';
import { companyHeaders, drawnForPage } from '@/lib/company';
import { askBeforeStopping, importBelongsTo } from '@/lib/imports';
import { sayWhenUnanswered } from '@/lib/no-answer';
import { sendScans } from '@/lib/scan-sending';
import { scansSeenBy } from '@/lib/scans';
import { askBeforeLeaving, uploadsBelongTo } from '@/lib/uploads';

const pages = import.meta.glob<{ default: ComponentType }>('./pages/**/*.tsx');

// The uploads of whoever is signed in go on from page to page (W3.2).
function show(page: Parameters<typeof drawnForPage>[0]): void {
    drawnForPage(page);
    const auth = (page.props as { auth?: { user?: { id: number } | null; company?: { id: string; name: string } | null } } | undefined)?.auth;
    const user = auth?.user?.id ?? null;
    uploadsBelongTo(user);
    importBelongsTo(user);
    // What was scanned on this phone without a connection goes now (W15.5).
    scansSeenBy(user);
    if (user !== null && auth?.company) sendScans({ user, company: auth.company.id, company_name: auth.company.name }, '/inbox').catch(() => {});
}

createInertiaApp({
    title: (title) => (title ? `${title} · Recordant` : 'Recordant'),
    resolve: async (name) => {
        const page = pages[`./pages/${name}.tsx`];
        if (!page) throw new Error(`Page not found: ${name}`);
        return (await page()).default;
    },
    setup({ el, App, props }) {
        // Every request names the company its page was drawn for (W1.5, D-146).
        show(props.initialPage);
        // What the server says, when the page is in Filipino (W15.9).
        http.onResponse(answeredBody);
        router.on('navigate', (event) => show(event.detail.page));
        window.addEventListener('beforeunload', askBeforeLeaving);
        window.addEventListener('beforeunload', askBeforeStopping);
        stopAskingWhenLeft();
        sayWhenUnanswered();
        http.onRequest((config) => ({ ...config, headers: { ...config.headers, ...companyHeaders() } }));
        if (el) createRoot(el).render(<><App {...props} initialPage={answered(props.initialPage)} /><Toaster richColors position="top-right" /></>);
    },
    progress: { color: '#0f766e' },
});
