---
name: writing-laravel-rust-apps
description: Builds and refactors Recordant's Laravel for Rust code using the installed framework's bundled Markdown docs, resource-oriented handlers and idiomatic Laravel for Rust patterns. Use when adding features, routes, handlers, models, migrations, validation, jobs, mail, events, scheduling, or any backend code in the repository.
---

# Writing Laravel for Rust code in Recordant

Adapted from the Laravel for Rust starter template's skill (see `../README.md`). Paths and commands are relative to the repository root. Recordant's own rules are marked **In Recordant:**. Where they differ from general framework advice, they win.

## 1. Read the installed framework docs first

`laravel-rust` is pinned to an exact version (`=0.3.0` in `Cargo.toml`). The crate bundles the Markdown guides for that version. Check the relevant guide before using or changing a framework API. Never guess from Laravel (PHP) or other Rust frameworks: the APIs differ.

```sh
node .agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs
```

Start with `<docs>/documentation.md`, or open a guide directly:

| Topic | Guide |
| --- | --- |
| Layout, config, prelude | `structure.md`, `configuration.md`, `prelude.md` |
| Routing, handlers, middleware, requests, responses | `routing.md`, `handlers.md`, `middleware.md`, `requests.md`, `responses.md`, `urls.md` |
| Validation and errors | `validation.md`, `errors.md` |
| Database, queries, migrations, schema | `database.md`, `queries.md`, `migrations.md`, `schema.md`, `pagination.md` |
| Models, relationships, factories | `models.md`, `model-relationships.md`, `factories.md` |
| Auth, authorization, verification, passwords | `authentication.md`, `authorization.md`, `verification.md`, `passwords.md` |
| Queues, events, mail, notifications, scheduling, workflows | `queues.md`, `events.md`, `mail.md`, `notifications.md`, `scheduling.md`, `workflows.md` |
| Cache, session, storage, HTTP client, rate limiting | `cache.md`, `session.md`, `filesystem.md`, `http-client.md`, `rate-limiting.md` |
| Inertia, views | `inertia.md`, `views.md`, `head.md` |
| Time, strings, console | `time.md`, `strings.md`, `console.md` |
| Testing | `testing.md` |

## 2. Style and file organisation

- Check sibling files first and follow the established pattern rather than adding a second way to do the same job.
- Name types with domain nouns, operations with verbs, and predicates with `is_`/`has_`/`can_`. Keep names short when the module gives the context.
- Put high-level functions first, then the private helpers they call. Avoid catch-all `helpers`, `common` or `utils` modules.
- Extract a function when its name explains the caller, isolates a decision or removes real duplication, not to hit a line count.
- Prefer direct queries, concrete types and visible control flow over speculative abstractions (no repository traits or manager wrappers). Use early returns and `?` to keep the main path flat.
- **In Recordant:** comments explain *why*, never *what*. Where a rule comes from a decision or work item, name it (`D-104`, `W1.2`, `F3.1`), so the reader can find the reasoning.
- Keep a model, its enums, its policy and its factory in one file under `src/models/`.

### Where things live

| Thing | Location |
| --- | --- |
| Routes | `src/routes/web.rs` |
| Handlers | `src/http/handlers/` |
| Middleware | `src/http/middleware/` |
| Company guard | `src/tenancy.rs` (the only place that opens transactions) |
| Models, factories, policies | `src/models/` |
| Reusable domain actions | `src/actions/` (grouped by domain as it grows) |
| Queued jobs | `src/jobs/` |
| Storage (S3) clients | `src/storage.rs` |
| Test fixtures | `src/testing.rs` (`app::testing::fixtures`) |
| SQL for migrations | `database/sql/000N_*.sql`, run by `database/migrations/*.rs` |

## 3. Lean, resource-oriented handlers

- Keep handler modules to the standard actions: `index`, `create`, `store`, `show`, `edit`, `update`, `destroy`. When an operation doesn't fit, add a sub-resource module (for example `document_filings.rs` with `store`) instead of a custom verb.
- A handler reads as a short summary of the exchange:
  1. Typed inputs: `Authenticated<User>`, `Session`, `Params<Ulid>`, `Query<T>` (`#[laravel::query]`), and `Valid<T>` (`#[laravel::input]`) last.
  2. The company: `tenancy::current_company(&session, user.id)`.
  3. Authorization.
  4. The work, inside `tenancy::within(company, async |tx| ...)`.
  5. The response: `inertia::render(...)`, `Redirect`, or JSON.
- **In Recordant:** do not use route model binding (`post: Post`) or `#[model]` queries for company tables. They run outside the company guard. Load company rows with `db::query!(tx, ...)` inside `tenancy::within`. See the `recordant-company-isolation` skill.
- Move reusable multi-step operations into `src/actions/`, and slow or external work into jobs.

## 4. Queries, security and idioms

- Bind every value through `db::query!` placeholders. Never format untrusted input into SQL, and allow-list user-chosen sort columns.
- Authentication is not authorization, and validation is not authorization. **In Recordant:** another company's record is always 404, never 403.
- Every `#[laravel::input]` struct declares who may submit it: `#[validate(authenticated)]`, `#[validate(anyone)]` or an `authorize` hook.
- Read the time with `laravel::now()` (or `mfa::now()` for MFA codes), never `SystemTime::now()`, so tests can move time with `app.travel(...)`. Semgrep enforces this.
- Use readable durations: `5.minutes()`, `24.hours()`.
- No `dbg!`, `println!` or `eprintln!` in `src/` (Semgrep): output can leak document details into logs.
- Optional framework features are Cargo features on `laravel-rust`. Today these are `database-postgres` and `s3`; check `Cargo.toml` before using another driver.
- Keep `[lib] name = "app"`: tests import from `app::*`.
- Register routes, middleware, auth and migrations in `src/app.rs`.

## 5. Finish

Run `scripts/check.sh`, and fix the cause of any failure. Never weaken a check to get green.
