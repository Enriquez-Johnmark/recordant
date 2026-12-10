# 0003 — Fail-closed company guard plus composite company keys

**Status:** Accepted, 2026-10-21; updated 2026-12-09. Decisions D-052, D-075, D-121, D-124 (also D-127). Subject to spike criteria 5 and 6 (D-122).

> **Updated 2026-12-09 (D-121, D-124).** This ADR first assumed Officetul's tenancy model and MySQL, which has no row-level security. Recordant is now standalone with its own companies (ADR 0007) on PostgreSQL (ADR 0008). The guard and composite keys stay. PostgreSQL row-level security is added behind them. One user may belong to several companies, but every request works in one.

## Context

Many companies share one database. Tenancy packages often leave queries **unfiltered** when no company is set, and filters in code cover only the queries that use them (R15 §1). Real leaks came from cached logged-in pages, state left over between requests, guessable IDs and over-broad storage links (R15 §3). One leak of a client's confidential files would end trust and could be a reportable breach (D-032). Users who belong to several companies (D-124), such as bookkeepers, make a wrong-company read more likely.

## Decision

- **Guard:** every model, job and command on company data runs under a company context that **fails** when no company is known. Cross-company code uses one logged `run_as_system` escape, which still sets the company step by step.
- **Membership:** the current company comes from the session and the membership is checked on every request (D-124). Switching company regenerates the session.
- **Row-level security (D-121):** every company table has a forced PostgreSQL policy tied to the company set for each transaction. No company set → no rows. Only the migration and purge database users bypass it.
- **Database backstop:**
  - ULID keys;
  - `UNIQUE (company, id)` on parents and `(company, parent_id)` foreign keys on children, so no row can point at another company's row;
  - separate database users (D-061, D-099, D-101).
- **Requests:** another company's ID returns 404. Raw SQL is allowed only in an allow-listed database module.
- **Release gate:** a two-company test suite (route sweep, "list equals detail", job, search, preview and storage tests, plus a user in both companies) **blocks release**. A manual two-company check runs before each pilot, including our own pilot on the live app (D-127).

## Consequences

- **Good:**
  - A forgotten filter becomes an error, and RLS stops it a second time.
  - The database refuses cross-company links even if code is wrong.
  - The rules live in the database, so they survive a framework change (D-122 fallback).
  - Our own pilot can run safely on the live app.
- **Bad:**
  - Every table carries the company column, wider keys and a policy.
  - Every transaction must set the company; pooled connections must not carry it over. Ops scripts need the explicit escape.
  - The framework's support for RLS per transaction is unproven until the spike (OQ-034).
  - The test suite must stay complete as routes are added.

## Alternatives considered

- **Guard in code only:** one bug is one leak. PostgreSQL makes a second layer available.
- **RLS only:** errors would show as silent empty pages, and the composite keys would be lost.
- **Database per company:** strongest, but high ops cost for a small team.
