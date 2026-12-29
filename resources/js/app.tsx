import '../css/app.css';
import { createInertiaApp, http, router } from '@inertiajs/react';
import type { ComponentType } from 'react';
import { createRoot } from 'react-dom/client';
import { companyHeaders, drawnForPage } from '@/lib/company';
import { askBeforeStopping, importBelongsTo } from '@/lib/imports';
import { askBeforeLeaving, uploadsBelongTo } from '@/lib/uploads';

const pages = import.meta.glob<{ default: ComponentType }>('./pages/**/*.tsx');

// The uploads of whoever is signed in go on from page to page (W3.2).
function show(page: Parameters<typeof drawnForPage>[0]): void {
    drawnForPage(page);
    const user = (page.props as { auth?: { user?: { id: number } | null } } | undefined)?.auth?.user?.id ?? null;
    uploadsBelongTo(user);
    importBelongsTo(user);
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
        router.on('navigate', (event) => show(event.detail.page));
        window.addEventListener('beforeunload', askBeforeLeaving);
        window.addEventListener('beforeunload', askBeforeStopping);
        // A page that asks again and again, for a preview on its way for example,
        // is left without a request under way: WebKit calls that an error.
        window.addEventListener('beforeunload', () => router.cancelAll({ sync: false, prefetch: false }));
        http.onRequest((config) => ({ ...config, headers: { ...config.headers, ...companyHeaders() } }));
        if (el) createRoot(el).render(<App {...props} />);
    },
    progress: { color: '#0f766e' },
});
