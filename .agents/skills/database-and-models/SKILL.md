---
name: database-and-models
description: Builds Recordant's database code - raw SQL migrations with row-level security, typed queries through the company guard, ULID keys, models for non-company tables, and factories. Use when writing migrations under database/, querying the database, or adding models under src/models/.
---

# Database, models and migrations in Recordant

Adapted from the Laravel for Rust starter template's skill (see `../README.md`). For framework details, read `database.md`, `queries.md`, `migrations.md`, `schema.md`, `models.md`, `model-relationships.md`, `factories.md` and `pagination.md` in the installed docs (`node .agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs`). For anything touching company data, also load `recordant-company-isolation`.

## Queries

- **In Recordant:** company tables (`companies` and every table with `company_id`) are read and written only with `db::query!(tx, "...")` inside `tenancy::within(company, async |tx| ...)`. Semgrep fails any other query that names them.
- Bind values with `{placeholder}` in `db::query!`. Never build SQL from strings that hold user input. Allow-list any user-chosen sort column.
- Cast a placeholder in SQL when PostgreSQL can't infer its type: `{date}::date`, `nullif({reference}::text, '')`.
- Read rows into a struct with `#[derive(db::FromRow)]` and `.select_as::<T>()` / `.select_one_as::<T>()`, or one value with `.scalar()`.
- Pair every list with a deterministic `ORDER BY` that ends in a unique column (`ORDER BY created_at, id`).

## Keys

- **In Recordant:** company-table keys are ULIDs (`varchar(26)` with `CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$')`). In Rust use `laravel::str::Ulid`, created with `laravel::str::ulid()` before the insert. Don't rely on database defaults or `RETURNING id`.
- Company-table primary keys are `(company_id, id)`. References between company tables include `company_id`.
- `users.id` stays `bigint` (framework table).

## Models

- `#[model]` structs derive `Clone`, `Debug` and `Serialize`; don't derive them again. Mark database defaults with `#[default]`, and wrap nullable columns in `Option<T>`.
- Annotate secrets with `#[serde(skip)]` (`password`, `remember_token`, `mfa_secret`) so they never reach Inertia props or JSON.
- **In Recordant:** use `#[model]`, `create!`, `update!` and route model binding only for tables **without** `company_id` (today `users`). Model queries run on the default connection, outside the company guard.
- Keep a model, its enums, its policy and its factory in one file under `src/models/`, re-exported from `src/models/mod.rs`.
- Relationships are never lazy-loaded. Eager load with `.with(...)`, and count with `with_count`.

## Migrations

- Migrations are Rust files in `database/migrations/`, compiled in by `build.rs`. Each runs in a transaction (`tx: &mut Transaction<'_>`).
- **In Recordant:** migrations are forward-only and **never edited after they are committed**, even before anything is deployed. Write a new migration instead. A rebuild that would lose data must refuse to run when rows exist (see `database/sql/0004_ulid_keys.sql`).
- **In Recordant:** our own tables are created in SQL files (`database/sql/000N_name.sql`) run with `tx.query(include_str!(...)).unprepared()`, because row-level security, policies, grants, triggers and roles have no schema-builder helpers. Framework tables (users, sessions, cache, queue) use the framework's macros, except that their time columns were converted to `timestamptz` (`0006_time_zones.sql`).
- A new company table needs:
  - forced row-level security;
  - a `company_isolation` policy `TO recordant_app, recordant_purge`;
  - explicit grants;
  - ULID keys;
  - composite foreign keys;
  - `timestamptz` columns.

  `tests/schema.rs` checks all of these from PostgreSQL's catalog, plus the exact grants of every role.
- **In Recordant:** every time column is `timestamptz`, never `timestamp`. The framework sends times as `timestamptz`, and its schema builder's `timestamp()`, `timestamps()` and `soft_deletes()` make columns without a time zone, which read back shifted by the server's offset (eight hours on a Manila server). After a framework migration that adds one, convert it in a new SQL migration; `timestamps_carry_a_time_zone` allows none. A date with no time of day is a `date`.
- Migrations must work as an ordinary owner with no `SUPERUSER` or `BYPASSRLS` (managed PostgreSQL). `scripts/check-managed-postgres.sh` runs them that way. A security-definer function gets its own unprivileged owner (see `0003_company_lookup.sql`).
- Several test databases on one server run migrations at the same moment, so creating a cluster-wide object (a role) must be safe against that race (see `0002_tenancy.sql`).
- A unique index on a live table is built `CONCURRENTLY` in its own migration taking `&AnyConnection` (no transaction).

## Write-once data

`versions`, `original_files`, `activity_log` and `activity_chain` are write-once: triggers block `UPDATE`, `DELETE` and `TRUNCATE` for everyone but `recordant_purge` (D-061, D-101, D-149); `derived_files` may be deleted and added again, never updated. Never add a grant or code path that changes them. A Version is recorded only by `versions::add`, which needs the `Stored` receipt from `Storage::put_original` (object before row, D-075), and its number comes from the Document's counter, never from code.
