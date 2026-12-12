import '../css/app.css';
import { createInertiaApp, http, router } from '@inertiajs/react';
import type { ComponentType } from 'react';
import { createRoot } from 'react-dom/client';
import { companyHeaders, drawnForPage } from '@/lib/company';

const pages = import.meta.glob<{ default: ComponentType }>('./pages/**/*.tsx');

createInertiaApp({
    title: (title) => (title ? `${title} · Recordant` : 'Recordant'),
    resolve: async (name) => {
        const page = pages[`./pages/${name}.tsx`];
        if (!page) throw new Error(`Page not found: ${name}`);
        return (await page()).default;
    },
    setup({ el, App, props }) {
        // Every request names the company its page was drawn for (W1.5, D-146).
        drawnForPage(props.initialPage);
        router.on('navigate', (event) => drawnForPage(event.detail.page));
        http.onRequest((config) => ({ ...config, headers: { ...config.headers, ...companyHeaders() } }));
        if (el) createRoot(el).render(<App {...props} />);
    },
    progress: { color: '#0f766e' },
});
