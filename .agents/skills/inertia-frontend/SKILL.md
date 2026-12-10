---
name: inertia-frontend
description: Builds Recordant's Inertia v3, React 19, TypeScript and Tailwind CSS 4 pages and forms with shadcn/ui components. Use when creating or editing files under resources/js/, resources/css/ or resources/views/, or wiring Inertia responses and shared props.
---

# Inertia front end in Recordant

Adapted from the Laravel for Rust starter template's skill (see `../README.md`). Read `inertia.md` in the installed docs for the server side (rendering, shared props, flash data, errors, testing). For client-side Inertia v3 APIs, the official docs at inertiajs.com apply, but their server examples are PHP: always use the Rust API from the installed `inertia.md`.

## Layout

- `resources/js/app.tsx`: the client entry point.
- `resources/js/pages/`: pages. `inertia::render("Inbox", ...)` renders `pages/Inbox.tsx`.
- `resources/js/components/`: our components. `components/ui/` holds shadcn/ui components (D-129); add more with the shadcn CLI rather than by hand.
- `resources/js/layouts/`, `resources/js/lib/`, `resources/js/types.ts`.
- `resources/views/app.html`, `resources/css/app.css` (Tailwind 4 with `@theme`; no `tailwind.config.js`).
- `src/http/middleware/handle_inertia_requests.rs`: shared props (app name, a safe user summary), history encryption and the error page.

## Server to page

- Pass only the props the page needs. Never pass secret columns. Shared user props are a fixed summary (`id`, `name`, `email`).
- **In Recordant:** never put another company's data, or anything a role may not see, into props, even hidden. Props are readable by the user.
- After `POST`/`PUT`/`PATCH`/`DELETE`, return a redirect. Validation errors redirect back with field errors.
- One-time messages: `inertia::flash("toast", ...)` before the redirect, read from `usePage().flash` after checking the value's type.

## React and TypeScript

- Type every page's props to match the Rust `props! { ... }`. Ids are `string` (ULIDs), never `number`.
- TypeScript is strict (`noUncheckedIndexedAccess`, `exactOptionalPropertyTypes` and more, see `tsconfig.json`). Handle `undefined` instead of asserting it away.
- Use Inertia's `<Link>` for internal links, and `<Form>` or `useForm` for forms.
- **In Recordant:** accessibility is checked by oxlint's jsx-a11y rules. Every input has a label, images have `alt`, nothing clickable is a bare `div`, and no `autoFocus`.
- **In Recordant:** never use `dangerouslySetInnerHTML`; render document text as React children (Semgrep enforces this).
- **In Recordant:** show times only through `formatTime` in `resources/js/lib/format.ts` (W1.12). It shows Asia/Manila time whatever the viewer's zone is, and refuses a string without an offset. `toLocaleString`, `Intl.DateTimeFormat` and `getHours()` elsewhere fail Semgrep (`recordant.times-shown-through-format`).

## Checks (not Vite Plus)

**In Recordant:** the template's Vite Plus checks (`vp check`) are not used here. Run from the repository root:

```sh
npm run typecheck   # tsc --noEmit
npm test            # unit tests (*.test.ts, Node's test runner, in UTC)
npm run lint        # oxlint, warnings are errors
npx vite build      # production build
```

`scripts/check.sh` runs all three. `tests/browser/inbox-flow.cjs` is the end-to-end browser check for the Inbox.
