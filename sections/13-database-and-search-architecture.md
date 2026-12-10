# 13 — Database and Search Architecture

## 1. Purpose

Decide **which database and search approach** Recordant uses, how search stays fast, useful and exact about who may see what, and how the database itself backs up company isolation. The tables themselves are in [Section 16](16-erp-integration-and-data-model.md).

## 2. Status

**Owner agreed (Round 17, D-121, D-122), 2026-12-09.** Rewritten for the standalone app (D-115). This replaces the shared Officetul MySQL design (D-074 and D-078, superseded by D-121). The search rules from Round 12 (D-064 to D-068) still stand; D-121 moves them onto PostgreSQL. Research: [R16](../research/R16-search-architecture.md) (search) and [R17](../research/R17-data-model-and-erp-integration.md) §6–§8 (database), both 2026-10-20, with [R15](../research/R15-tenant-isolation-and-permissions.md) §1.4 on row-level security. PostgreSQL text-search details in §5 that no research note covers yet are marked **Working assumption**. Everything here is proven in the framework spike before the build (D-122).

## 3. Executive Summary

- **PostgreSQL, managed, current major version.** It is the framework's default. *(D-121)*
- **Two isolation layers in the database path:**
  - the fail-closed company guard in our code (D-052);
  - **row-level security** on every company table as the backstop (D-121).

  Composite company keys stop cross-company references (D-075).
- **Search starts on PostgreSQL full-text search**, behind the same swappable search port (D-064, D-121). The company and access check sits inside the same query. Folder moves, Trash and permission changes take effect on the next search. There is no new server to run.
- **Text-search setup** *(Recommendation)*:
  - the `simple` configuration with `unaccent`, because PostgreSQL has no Filipino stemmer (**Working assumption**, to verify);
  - `websearch_to_tsquery` for what users type;
  - a GIN index.
- **Trigram matching (`pg_trgm`)** for identifiers and short fields such as titles and Contact names. It gives some typo help where it matters most. *(Recommendation)*
- **What we give up for now:**
  - no typo tolerance inside long OCR text ("Meralko" in a scan finds nothing);
  - snippets are built in our own code from per-page text;
  - ranking on long scanned documents still has to be measured.

  We move to a search engine such as **Meilisearch** when measured triggers fire. *(D-064)*
- **Numbers get special handling:** TINs and invoice and receipt numbers go in their own lookup table, found with or without dashes. *(D-066)*
- **Search never hints and never remembers:**
  - no suggestions from other people's documents;
  - no stored search terms, only daily counts, and none in database logs either. *(D-067)*

## 4. Business Context

Search is the reason clients digitise: "find the Meralco bill for March", "find everything with this supplier's TIN". Two failures would hurt most:
- **Showing a hidden document.** This is a privacy breach (D-056).
- **Search too slow or too literal to trust.** Users would go back to paper.

Recordant holds many companies in one database (D-115, D-124), so a single missed company filter would expose one client to another. That is why the database adds its own check behind our code.

The pilot (our own company, then one external client, D-127) is small. Exactness and simplicity come first. Speed and typo tolerance are measured before we pay for them.

## 5. Verified Research Findings

| Finding | Source |
|---|---|
| Laravel for Rust uses PostgreSQL by default; MySQL and SQLite are optional | [S-023, S-024](../sources/SOURCE-REGISTER.md); [REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md) §2 |
| Laravel for Rust support for row-level security, triggers and restricted database users in migrations was not found on the pages read | REPLAN §2; OQ-034 |
| PostgreSQL has `tsvector` with per-language configurations, `ts_rank` / `ts_rank_cd` and `ts_headline`. The manual warns `ts_headline` "can be slow" and its output is not safe HTML | R16 §3.6 |
| No Tagalog or Filipino text-search configuration was checked; no engine we looked at stems Filipino | R16 §3.6, §3.7 |
| PostgreSQL row-level security exists, but table owners bypass it unless `FORCE ROW LEVEL SECURITY` is set | R15 §1.4; R17 §8 |
| PostgreSQL supports partial unique indexes (`… WHERE state = 'official'`) | R17 §2.4 |
| PostgreSQL schema changes are transactional and can be rolled back | R17 §8 |
| Meilisearch Community Edition is MIT-licensed (v1.55.0); sharding is Enterprise-only, and replication probably is too (from a search excerpt only) | R16 §3.2 |
| Meilisearch stops indexing a field after 65,535 word positions, so long scans must be indexed page by page | R16 §3.2 |
| Typesense keeps the whole index in RAM (about 2–3× the text) and recommends 3 servers | R16 §3.3 |
| The transactional outbox pattern keeps an external index in step; a relay may publish more than once | R16 §5.2 |

**Working assumptions to verify** (from the PostgreSQL manual; not yet in a research note):

| Assumption | Why it matters |
|---|---|
| The `simple` configuration lower-cases words and has no stemming and no stop words, so short words such as "or" are kept | Taglish and identifiers are not mangled by an English stemmer |
| PostgreSQL ships no Filipino or Tagalog stemmer | We use `simple`; affixed words (*binayaran*) stay a known gap |
| `unaccent` can be added to a copy of `simple`, so "Parañaque" and "Paranaque" match | Accented names and places |
| `websearch_to_tsquery` reads quoted phrases, `-word` and the word `or` as search operators | The query helper must remove "OR" (a type alias, D-023) before calling it |
| A `tsvector` is limited to about 1 MB, and word positions above 16,383 are not kept separately | Long OCR text needs the per-Version cap (D-065) |
| `pg_trgm` gives similarity matching with a GIN index | Identifier and short-field typo help |
| Database slow-query logs can include parameter values unless configured not to | Search terms must never reach logs (D-067) |

## 6. Technical Analysis

### 6.1 Search design *(D-064 to D-067, D-121; R16 §4)*

1. **One entry point.** A `DocumentSearch` port with a PostgreSQL adapter now and a search-engine adapter later. Both share one set of contract tests, including the two-company and hidden-folder cases (D-052). The browser never talks to a search engine.
2. **Search table** (`document_search_rows`, Section 16). One row per searchable Version. It holds a weighted `tsvector` built by our worker: title (weight A), Document type and details (B), and OCR text up to the cap (D). A GIN index covers it. Per-page text sits in `version_page_texts` for snippets with page numbers. *(Recommendation)*
3. **Text-search configuration.** A Recordant configuration copied from `simple`, with `unaccent` added. The name is fixed in the index and the query, so both always agree. *(Recommendation; Working assumption that this fits a managed service, §14)*
4. **Access filter inside the query.** The search query joins Documents, Versions, Folders and grants live. Results, counts and facets all come from the same filtered query. Row-level security adds the company condition again underneath (§6.5).
5. **What each person searches (D-065).**

   | Access level | Searches |
   |---|---|
   | View | Details and the Official version's text |
   | Contribute / Manage | Also Drafts; Superseded and Withdrawn text with "Include history" |
   | Manage | "Search Trash", kept separate |

6. **Query helper.**
   - It first pulls out words such as "OR" or "2307" and turns them into Document type filters.
   - It detects identifiers and looks them up in their own table (D-066).
   - It drops Filipino particles (*ang*, *ng*, *mga*, *sa*…) from the query, since `simple` keeps every word (R16 §4.8 list). *(Recommendation)*
   - The rest goes to `websearch_to_tsquery`. All words must match by default.
   - The last word may be partial: the helper adds it as a prefix term (`:*`). *(Recommendation)*
7. **Ranking.** `ts_rank_cd` on the weighted vector, then newest first. To be checked in the search test (D-068). *(Recommendation)*
8. **Snippets.** Built in our code from the per-page text of each result, with page numbers (FEATURES F4.17). `ts_headline` is optional, not needed. Snippet text is escaped in React, because OCR text is untrusted (R16 §4.7).
9. **Trigram matching** *(Recommendation)*. `pg_trgm` indexes on:
   - the identifier table (partial and mistyped numbers);
   - titles, Contact names and Project names.

   It is not used on the OCR text itself. A trigram match only ranks documents the user may open. It never produces a "Did you mean…?" (D-067).
10. **Taglish:** a product-wide list of synonyms (e.g. *resibo* → receipt) is applied by the query helper (FEATURES F9.5). Affixed Filipino words (*binayaran*) are a known gap for every engine.

**Query shape** *(illustrative; Recommendation)*:

```sql
SELECT d.id, ts_rank_cd(s.search_vector, q) AS rank
FROM document_search_rows s
JOIN documents d ON (d.company_id, d.id) = (s.company_id, s.document_id)
JOIN versions  v ON (v.company_id, v.id) = (s.company_id, s.version_id)
WHERE s.company_id = :company            -- our guard (D-052); RLS adds it again
  AND s.search_vector @@ :q              -- built by the query helper
  AND d.trashed_at IS NULL
  AND d.acl_folder_id IN (/* folders this person may open */)
  AND v.state IN (/* states allowed for that Access level, D-065 */)
ORDER BY rank DESC
```

### 6.2 Switch triggers *(D-064)*

| Trigger | Measure |
|---|---|
| Speed | 95% of searches slower than 1.5 s on production data |
| Typos | More than 10% of searches find nothing, and the test shows a search engine would find most of them |
| Scale | More than about 20 GB of searchable text |
| Product | A paying client requires typo-tolerant search |

Each trigger must hold for two consecutive weeks. The counts behind them are kept without storing search terms (D-067). When one fires, a search engine is added behind the same port (FEATURES F16.1), fed by a `search_outbox` table (R16 §5.2).

### 6.3 Sizing *(Estimate; R16 §6, R17 §6.1)*

| Scale | Searchable text | Core tables |
|---|---|---|
| Year 1: 20 companies × 5,000 Documents | ≈ 1.7 GB | under 1 GB |
| Long run: 100 companies × 50,000 Documents | ≈ 85 GB | ≈ 35 GB, plus 18–150 GB of Activity log a year |

The earlier full-text index sizes were for MySQL. The GIN index size on PostgreSQL is **not re-estimated**; the load test measures it. At year-1 scale every option is cheap, so the choice is about effort and exactness. Run a 1-million-document load test before passing about 1 million Documents.

### 6.4 Database practice *(D-121; R17 §6)*

- **Managed PostgreSQL, current major version** (D-121). Major upgrades are deliberate: tested first on a restored copy, with the full test suite. *(Recommendation)*
- **Extensions:** `unaccent` and `pg_trgm`; `btree_gin` only if the load test shows the company column must sit inside the GIN index. The managed service must offer them (Section 14). *(Recommendation)*
- **Migrations** are small, one change each, and run in a transaction, so a failed change rolls back (R17 §8). Index builds on large tables run separately, without locking writes. *(Recommendation)*
- **Times:** `timestamptz` with microseconds, stored in UTC, shown in Asia/Manila (D-063 as amended by D-121).
- **Separate database roles** *(Recommendation, following D-061, D-099, D-101)*:

  | Role | Can do |
  |---|---|
  | Owner (migrations only) | Owns the tables; never used by the running app |
  | Web app | Reads and writes company tables; insert and read only on log tables |
  | Pipeline worker | Only the pipeline tables (D-099) |
  | Purge | Exit deletion and erasure redaction only (D-101) |
  | Staff console | Companies and usage figures only; no document tables (D-095) |

  No role used by the app owns a table or may bypass row-level security.
- **Search terms stay out of logs:** queries use bind parameters, and the database's statement logging is set not to record parameter values (D-067). *(Recommendation; Working assumption that the managed service allows it)*
- The hot tables (about 15–20 GB at full scale) should fit in the database's memory cache.
- The Activity log has no foreign keys, so it can be split by date if it passes about 500 million rows.

### 6.5 Isolation in the database *(D-052, D-121; R15 §1.4)*

Three checks stand between one company and another:

| Layer | What it does | If it fails |
|---|---|---|
| 1. Fail-closed company guard (code) | Any query, job or command without a known company stops with an error (D-052) | Caught by layer 2 |
| 2. Row-level security (database) | Each request sets the current company for its transaction. Every company table has a policy: the row's `company_id` must equal that setting. With no setting, no rows match | Caught by tests and layer 3 for writes |
| 3. Composite company keys (database) | A row can only point at a row of the same company (D-075) | — |

**Rules** *(Recommendation)*:
- Row-level security is switched on **and forced** on every company table, so even the table owner is filtered (R15 §1.4).
- The company setting is set **per transaction**, never per connection, so a pooled connection can't carry one company's setting into another request. Whether the framework allows this is spike item 5 (D-122, OQ-034).
- Jobs that cover every company (fixity sweep, orphan sweep, chain checks) work **one company at a time**, setting the company each time. There is no "all companies" role for the app.
- Database checks of unique and foreign keys may ignore row-level security (**Working assumption**). So every unique key on a company table includes `company_id`. This stops a duplicate check from revealing another company's data.
- The two-company isolation suite runs with row-level security **on** and, separately, with the code guard bypassed in a test build, to prove each layer alone (D-052, F1.14).

Row-level security is a backstop, not the main control. Our code still filters every query; the database catches what the code misses.

## 7. Alternatives and Trade-offs

| Question | Options | Choice |
|---|---|---|
| Database | MySQL / **PostgreSQL** | PostgreSQL (D-121): the framework default; row-level security, partial indexes and transactional migrations; the reason for MySQL (a database shared with Officetul) is gone |
| Search engine | **PostgreSQL full-text first** / Meilisearch first / Typesense / OpenSearch | PostgreSQL first: exact and immediate access, nothing new to run; a search engine when triggers fire (D-064) |
| Text-search configuration | **`simple` + `unaccent`** / `english` / both | `simple`: no Filipino stemmer exists, and English stemming would mangle Filipino words and identifiers. The search test (D-068) checks whether an extra English vector helps *(Recommendation)* |
| Typo help | None / **trigram on identifiers and short fields** / search engine now | Trigram where it is cheap; body-text typos wait for the D-064 trigger *(Recommendation)* |
| Highlighting | `ts_headline` / **our own snippets from per-page text** | Our own: page numbers, safe escaping, no slow re-parse (R16 §3.6) |
| Sync to a search engine | **Own outbox (later)** | When a search engine arrives: every change, including bulk ones, reaches it |
| Suggestions | Company-wide / **none** / per-user later | None: a suggestion can reveal a hidden document (D-067) |
| Isolation | Code guard only / **code guard + row-level security** / separate database per company | Guard plus RLS (D-121); a database per company is too much to run for a small team |

## 8. Recommendation

Adopt §6. Build the engine-independent parts first, so a later switch means a new adapter and a re-index rather than a redesign:
- the search port;
- the search table and per-page text;
- the identifier table;
- the query helper;
- the per-Access-level rule;
- the contract tests.

Prove row-level security, the per-transaction company setting, triggers and the database roles in the spike (D-122 item 5) before any of this is built.

## 9. Cost and Operational Implications

- **First stages:** no new service. The GIN and trigram indexes add disk to our database (§6.3). Routine database upkeep (autovacuum) keeps the indexes tidy after deletes; there is no nightly rebuild job (**Working assumption**, to confirm in the load test).
- **Later switch:** a new adapter, the outbox, a re-index, and one more service to secure, back up and monitor.
- **Hosting:** the managed PostgreSQL service must offer the extensions in §6.4 and allow the logging settings (Section 14). No provider is chosen yet (D-125).

## 10. Risks and Limitations

Section 19 is the single home for risks (D-110c). Rows here are the ones this section affects.

| ID | Risk | Mitigation |
|---|---|---|
| RK-47 | **PostgreSQL full-text is slow** on common words at scale | Triggers; load test before 1M Documents; search-engine path ready |
| RK-48 | **Users expect typo tolerance** and trust search less | Measure the zero-result rate; trigram on identifiers and names; Taglish synonyms; switch trigger |
| RK-87 | **The framework can't use row-level security** or set the company per transaction | Spike item 5 (D-122); if it fails, the owner chooses the fallback |
| — | **Row-level security gives false comfort**: a role that owns tables or may bypass it is used by mistake | Forced RLS; app roles own nothing; a test that connects as each app role and checks it sees no rows without a company *(New; for Section 19)* |
| — | **"OR" read as an operator** by `websearch_to_tsquery` | The query helper removes type aliases first; covered by the search test (D-068) *(New; for Section 19)* |

RK-49 (a shared full-text setting rebuilding other Officetul modules' indexes) and RK-50 (the MySQL upgrade) no longer apply (D-115, D-121).

## 11–12. Questions and Decisions

Grilling Round 12, Q1–Q5 (search rules); Round 17 Q5 (database, D-121) and Q6 (spike, D-122).

## 13. Confirmed Decisions

| ID | Decision |
|---|---|
| D-064 | Search behind a swappable port, access filter in the same query; search engine when triggers fire. Engine changed to PostgreSQL by D-121 |
| D-065 | What each Access level searches; Trash and history separate |
| D-066 | Identifier table for TINs and invoice and receipt numbers |
| D-067 | No cross-document suggestions; no stored search terms |
| D-068 | Search and leak test on the benchmark set before the first external client |
| D-075 | Technical defaults (shared with Section 16). The Officetul-specific parts lapse with D-115; the Official-version index changes with D-121 |
| D-121 | PostgreSQL (managed, current major version); row-level security behind the company guard; PostgreSQL full-text behind the search port; `timestamptz`. Supersedes D-074 and D-078 |
| D-122 | Framework spike first, including row-level security, triggers and an insert-only log user (item 5) |

## 14. Open Questions

- Can Laravel for Rust set the company per transaction, force row-level security, and create triggers and separate roles in migrations? (OQ-034; spike item 5.)
- How does PostgreSQL's parser split `123-456-789-000`, `2550Q` and `OR#4521`? (Test on the chosen version.)
- Is any Filipino or Tagalog dictionary usable, and would it help Taglish? (**Working assumption:** no; `simple` until the search test says otherwise.)
- Does the chosen managed PostgreSQL offer `unaccent`, `pg_trgm` and `btree_gin`, and let us stop parameter values appearing in logs? (Hosting, D-125.)
- How fast are full-text search and row-level security together with millions of OCR-like rows on our server class? How big is the GIN index? (Load test.)
- The exact BIR TIN format for the identifier pattern (tax adviser, D-027).

## 15. Dependencies

Depends on D-026, D-049, D-050, D-052, D-053, D-056, D-060, D-121, D-122 and D-124. Feeds Section 14 (database requirements), Section 16 (tables), Section 17 (scope), Section 18 (cost) and Section 20 (architecture); FEATURES Stages 1 and 4.

## 16. Sources

R15, R16 and R17 (all accessed 2026-10-20), especially the PostgreSQL manual pages on text-search controls, partial indexes, row security and transactional DDL, and the Meilisearch and Typesense documentation. Laravel for Rust pages S-023 and S-024 (accessed 2026-12-09). The PostgreSQL items in the §5 "Working assumptions" table still need a research note with cited sources.

## 17. Next Steps

- [x] Search approach and switch triggers agreed (D-064), moved to PostgreSQL (D-121)
- [x] Search coverage, identifiers and privacy agreed (D-065 to D-067)
- [x] Search test agreed (D-068)
- [x] Database engine agreed (D-121)
- [ ] Spike item 5: row-level security, triggers and the insert-only log user (D-122)
- [ ] Research note verifying the §5 Working assumptions
- [ ] Parser test for identifier formats
- [ ] Search and leak test, including `simple` against an extra English vector (D-068)
- [ ] Load test before about 1M Documents