# 0008 — PostgreSQL with row-level security and full-text search

**Status:** Accepted, 2026-12-09. Decisions D-121 (also D-052, D-063, D-064, D-122). Supersedes [0002](0002-mysql-fulltext-behind-search-port.md) on the engine; the search port stays. Subject to spike criterion 5 (D-122).

**Spike criterion 5 passed (2026-12-09), framework confirmed (D-133, 2026-12-10):** forced row-level security, write-once triggers and the restricted app and purge roles are all created by migrations and proven by the isolation tests. The open point that production connects as the app role itself, with roles made by provisioning, moves to W1.2.

## Context

MySQL was chosen because Documents shared Officetul's database (D-074, D-078). That reason ended with D-115: Recordant owns its database. Laravel for Rust uses PostgreSQL by default (S-023). Company isolation is the most important control in the product (D-052). The guard lives in code, so one bug can still leak. Search must keep the access filter inside the query (D-056).

## Decision

- The database is **managed PostgreSQL**, current major version, with point-in-time restore (D-121, D-125).
- **Row-level security** is a second layer behind the fail-closed company guard (ADR 0003). Every company table has a forced policy tied to the company set for each transaction. If no company is set, it returns no rows.
- **Full-text search** uses PostgreSQL behind the same search port (D-064). The company and access filter stays in the same query; counts and facets come from it.
- The identifier table (D-066), no stored search terms (D-067) and the contract tests stay.
- The move-to-engine triggers in D-064 stay. A dedicated engine fits behind the port later.
- Times are `timestamptz` with microseconds, stored in UTC (amends D-063).

## Consequences

**Good:**
- A forgotten filter in code meets a second, database-level wall.
- Partial unique indexes, triggers and per-user grants are native, which suits write-once Versions and insert-only logs (ADR 0004).
- Text search configurations and trigram matching give more room before a search engine is needed.
- The schema, policies and triggers carry over if the spike fails and we fall back to Laravel (PHP) (D-122).

**Bad:**
- The framework may not support RLS, `SET LOCAL` per transaction or restricted database users. Not found on its pages; the spike must prove it (OQ-034, RK-87).
- Every transaction must set the company. A pooled connection must never keep one company's setting.
- PostgreSQL ships no Filipino text search configuration (Working assumption, to confirm). Taglish search relies on simple matching, the identifier table and the search test (D-068).
- Only the migration and purge database users may bypass RLS; ops commands otherwise set the company step by step.

## Alternatives considered

- **Stay on MySQL 8.4:** no row-level security, weaker full-text search, and no remaining reason to prefer it.
- **A search engine from day one:** access lists in the index and one more service. Still rejected for now (ADR 0002 reasoning).
- **Database per company:** strongest isolation, but high operating cost for a small team.
