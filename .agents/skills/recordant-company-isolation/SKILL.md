---
name: recordant-company-isolation
description: Recordant's company isolation rules - the company guard (tenancy::within), row-level security, ULID keys, 404 for other companies' records, and how to test them when tests run as a database superuser. Use for ANY change that reads or writes a company table, adds a route, job, migration or table, or touches tenancy, memberships, uploads, documents or the log.
---

# Company isolation in Recordant

Recordant keeps many client companies in one database. One company seeing another's documents is the worst bug this product can have. These rules come from W1.2 in `docs/planning/ROADMAP.md`, ADR 0003 and ADR 0008, and decisions D-052, D-075, D-104 and D-121.

## The guard

- Every query on a company table runs inside `tenancy::within(company, async |tx| ...)` and uses that `tx`: `db::query!(tx, "...")`. `within` sets `app.company_id` for the transaction only and switches to the restricted `recordant_app` role, so PostgreSQL's row-level security applies.
- Company tables are `companies` and every table with a `company_id` column: today `memberships`, `roles`, `documents`, `versions`, `original_files`, `derived_files`, `previews`, `activity_log`, `uploads`, `invitations`, `folders`, `folder_grants`, `version_states`, `document_types`, `document_type_fields`, `sensitivity_folders`, `saved_filters`, `contacts` and `contact_people`, `projects`, `document_relations`. Within a company, Folders decide who opens a Document (W2.7): see `src/access.rs`. Admins manage every Folder except a Confidential one, where they hold only what a grant gives (W2.8, D-152).
- Get the company from `abilities::require(&session, user.id, Ability::...)`, which also checks the person's role there (W1.8); it uses `tenancy::current_company` underneath, which handlers never call directly. Never take a company id from the request.
- Only `src/tenancy.rs` opens transactions, sets `app.company_id` or switches roles. Semgrep enforces this (`recordant.company-tables-only-through-the-guard`, `recordant.transactions-only-in-the-guard`, `recordant.company-is-set-only-by-the-guard`).
- Do not use `#[model]` queries (`Post::query()`), `create!`, `update!` or route model binding (`post: Post`) for company tables. They run on the default connection, outside the guard. In production they fail with "no company is set". In tests they bypass isolation silently, because tests connect as a superuser.
- With no company set, a company query raises `no company is set for this transaction`. Never "fix" that by setting a company somewhere else. Find out why the guard was skipped.
- `users` has no `company_id`. Inside `tenancy::within`, row-level security shows only the current company's members; outside it (sign-in) every user is visible, so only sign-in code (`src/http/handlers/auth.rs`, `src/models/`) may query `users` there. Semgrep enforces this (`recordant.users-outside-the-guard-only-for-sign-in`). Never call `app_company_id()` in a policy subquery: the planner evaluates it while planning, before `CASE` can skip it; put the check in a PL/pgSQL function as `app_user_visible()` does.
- The sign-in lookup `user_company_ids()` is the one way to read memberships before a company is chosen. It is a narrow security-definer function owned by `recordant_lookup`.
- Documents and Versions are deleted only through `purge_trashed_document()` and `purge_trashed_version()`, owned by `recordant_purge`, from `src/trash.rs` (W2.10, D-155). A new table with rows about a Document or Version is emptied there too, in a new migration.
- `tenancy::within` links the Activity log entries a transaction wrote to the company's hash chain just before it ends (W5.1, D-161). An entry written outside it cannot be committed, unless the console's functions write it, which link at once. A test that commits, or runs `SET CONSTRAINTS ALL IMMEDIATE`, sees that refusal.

## Keys and references

- Company-table keys are ULIDs: `varchar(26)` with the check `^[0-9A-HJKMNP-TV-Z]{26}$`. In Rust they are `laravel::str::Ulid`, created with `laravel::str::ulid()`. Never use `i64` or a `String` for them. Users keep `bigint` keys (framework table).
- Primary keys of company tables are `(company_id, id)`. A reference from one company table to another includes `company_id`: `FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id)`. A row then cannot point at another company's row, whatever the code does.
- Every `*_id` column in a company table has a foreign key, unless it is listed on purpose in `tests/schema.rs` (today only `activity_log.subject_id` and `activity_chain.document_id`).

## Routes

- Another company's record answers **404**, the same as a record that does not exist. Never answer 403, and never use a different message or code path that shows the record exists.
- A record of the same company that the user may not touch is also 404 unless the page has a reason to say "not allowed".
- **Every new route gets a line in `ROUTES` in `tests/isolation.rs`** (`ForeignIds`, `OnlyOwn`, or `NoCompanyData` with a written reason, and the ability it needs, `None` only outside any company); the build fails without one. If it takes a body, teach `call_as` how to send a valid one, so the 404 or 403 is the route's and not validation's. The second sweep then proves a role without that ability gets 403.
- Parse route ids as `Params<Ulid>`, so a malformed id is rejected before any query runs.

## Migrations

- Migrations are forward-only and never edited once committed. To change something, write a new migration, even before anything is deployed. Past migrations show the pattern: `database/sql/000N_*.sql` run by a small Rust file with `.unprepared()`.
- A new company table needs, in the same migration:
  - `ENABLE` and `FORCE ROW LEVEL SECURITY`;
  - a `company_isolation` policy `TO recordant_app, recordant_purge` comparing `company_id = app_company_id()`;
  - explicit grants to `recordant_app`;
  - ULID keys;
  - composite foreign keys.

  `tests/schema.rs` fails if any of these is missing. Then update the exact grant list in `table_rights_are_exactly_as_designed`.
- Migrations must run as an ordinary database user (managed PostgreSQL): no `SUPERUSER`, no `BYPASSRLS`. `scripts/check-managed-postgres.sh` proves it.
- Use `timestamptz`, never `timestamp without time zone`.

## Testing isolation

Tests connect as a **superuser**, and a superuser skips row-level security. So:

- Seed with `app::testing::fixtures` (`company`, `member`, `document`); these write outside the guard on purpose. `app::testing::look_alike::create()` gives two look-alike companies with the same data and one person who works for both: use her for isolation tests, because her records in the other company pass every per-user filter and only the company filter keeps them out.
- To prove the database refuses something, run it inside `tenancy::within` (or after `SET LOCAL ROLE recordant_app`), never as the test's own connection.
- Check refusals with the `refused(result, "reason")` helper in `tests/tenancy.rs`: the specific reason, not just "an error".
- Every feature on company data gets a test with **two companies** and look-alike data. Company B's ids must give company A a 404, and B's rows must never appear in A's pages or JSON (`.missing(...)` on the Inertia props).
- Show that a new test can fail. Break the code it guards (remove the filter, the policy or the check), see the test fail for the right reason, then restore the code.

## Before you finish

Run `scripts/check.sh`. It runs the ignored-test check, formatting, the managed-PostgreSQL check, clippy, tests with coverage floors, the TypeScript check, oxlint, the build, the dependency audits and Semgrep. Do not lower a coverage floor or weaken a check to get green.
