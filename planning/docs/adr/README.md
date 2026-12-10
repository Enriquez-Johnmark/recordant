# Architecture decision records — Recordant

Short records of decisions that are **hard to reverse**, **surprising without context**, and **the result of a real trade-off**. The full architecture is in [Section 20](../../sections/20-architecture-proposal.md); the earlier research is [R21](../../research/R21-architecture-proposal.md). Confirmed decisions themselves live in [DECISION-LOG.md](../../DECISION-LOG.md); an ADR explains one or more of them and never overrides the log.

| ADR | Title | Decisions | Status |
|---|---|---|---|
| [0001](0001-native-module-in-shared-database.md) | Documents is a native Officetul module in the shared database | D-002, D-007, D-010, D-075 | Superseded by 0007 (2026-12-09) |
| [0002](0002-mysql-fulltext-behind-search-port.md) | MySQL FULLTEXT search first, behind a search port | D-064 | Superseded by 0008 (2026-12-09) |
| [0003](0003-fail-closed-company-guard-and-composite-keys.md) | Fail-closed company guard plus composite company keys | D-052, D-075, D-121, D-124 | Accepted 2026-10-21; updated 2026-12-09 (RLS added) |
| [0004](0004-hash-chained-activity-log-with-locked-digest.md) | Hash-chained Activity log with a locked daily Log digest | D-060–D-063 | Accepted 2026-10-21; wording updated 2026-12-09 |
| [0005](0005-locked-cross-region-backups-and-purge-ledger.md) | Locked backups in a second region, with a purge ledger and restore marker | D-079–D-085 | Accepted 2026-10-21; hosting note 2026-12-09 (D-125) |
| [0006](0006-folders-only-access.md) | Folders alone grant access; no per-Document permissions | D-053, D-093 | Accepted 2026-10-21; wording updated 2026-12-09 |
| [0007](0007-standalone-app-on-laravel-for-rust.md) | Standalone app on Laravel for Rust with Inertia | D-115, D-116, D-133 | Accepted 2026-12-09; confirmed after the spike 2026-12-10 |
| [0008](0008-postgresql-with-row-level-security-and-full-text-search.md) | PostgreSQL with row-level security and full-text search | D-121 | Accepted 2026-12-09 |
| [0009](0009-document-memory-built-into-recordant.md) | Document memory built into Recordant, from the Kronomind design | D-130, D-131 | Accepted 2026-12-10 |

## Conventions

- File name: `NNNN-short-slug.md`, numbered in order of writing.
- Sections: Title, Status (with date and decision IDs), Context, Decision, Consequences (good and bad), Alternatives considered. Under about 40 lines.
- Terms follow [GLOSSARY.md](../../GLOSSARY.md).
- A changed decision gets a new ADR that marks the old one "Superseded by NNNN"; old ADRs are not deleted.
- "Accepted" means the project owner confirmed the underlying decisions. Grilling Round 17 (the standalone re-plan) superseded 0002 with 0008 and updated 0003 to 0006. The framework spike (D-122) may still change 0003 and 0008 if row-level security can't be used. Recording the spike results and the module boundaries in a new ADR is a Recommendation.
