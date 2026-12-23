# 16 — Data Model and Integrations

## 1. Purpose

Define **what Recordant stores** (its tables, keys and rules), **how Documents connect to Contacts and Projects** (Links), **how the database keeps companies apart**, and **how stored files and database rows stay consistent**. Integrations with other systems come later, through a public API. Uses the agreed terms in [GLOSSARY.md](../GLOSSARY.md).

## 2. Status

**Owner agreed (Round 17, D-120, D-121, D-124), 2026-12-09.** Rewritten for the standalone app (D-115). This replaces the shared Officetul database design and its integration contract. The Round 12 data rules still stand where they don't depend on Officetul (D-069 to D-071, D-073, D-075); the expenses report rule (D-072) is dropped (D-120). Research: [R17](../research/R17-data-model-and-erp-integration.md) (2026-10-20); its MySQL and Officetul-specific parts are replaced. Keys, triggers, row-level security and database roles are proven in the framework spike before the build (D-122).

## 3. Executive Summary

- **Recordant owns all its data:** companies, users, memberships, roles, Documents, Contacts, Projects and logs, in its own PostgreSQL database (D-115, D-121).
- **One person, several companies.** A user has one login and a Company membership in each company they work for. Every request works in one company only. *(D-124)*
- **The database itself blocks the worst mistakes:**
  - a row can't point at another company's row (composite company keys, D-075);
  - a row of another company can't be read or written (row-level security, D-121);
  - a Document can't have two Official versions (a partial unique index);
  - a Version's content can't be changed (a write-once rule with a trigger backstop, D-075).
- **Links point to Contacts and Projects** inside Recordant: labelled, many-to-many, without copies. *(D-019, D-120)*
- **Links survive.** When a Contact or Project is deleted, its Documents stay and the Link is marked "deleted". *(D-069, D-120)*
- **One stored copy per company per file.** Duplicates filed on purpose share one copy, which is never shared across companies. *(D-070)*
- **Standard details are real fields; type-specific details are flexible** and filter by exact value at first. *(D-071)*
- **Stored files can be recovered from accidents but can still be deleted on purpose:** 35-day storage versioning, no object lock on Original files. *(D-073, D-098c)*
- **Integrations come later** through a public API and webhooks (FEATURES Stage 15). *(D-120)*

## 4. Business Context

The selling point is that a document lives with what it belongs to: a receipt with its supplier, a contract with its client and project (D-019, D-120). Accounting firms and agencies also work for many client companies at once (D-124). That only works if:
- Links don't break or leak when Contacts and Projects change;
- a person who belongs to several companies never mixes them up;
- the data model is strict enough that a small team can't accidentally mix two companies' data.

## 5. Verified Research Findings

| Finding | Source |
|---|---|
| Odoo stores attachments as `res_model` + `res_id`; deleting a record moves its Documents to Trash | R17 §3 |
| Frappe stores `attached_to_doctype` + `attached_to_name`; it blocks deleting a record with links, and otherwise deletes the attachments | R17 §3 |
| Odoo and Frappe add a real database column per custom field; a shared multi-company table can't do that per company | R17 §2 |
| PostgreSQL supports partial unique indexes, e.g. one row per Document `WHERE state = 'official'` | R17 §2.4 |
| PostgreSQL row-level security exists; table owners bypass it unless it is forced | R15 §1.4 |
| PostgreSQL schema changes can be rolled back inside a transaction | R17 §8 |
| Storage lifecycle rules filter by leading key prefix, so the storage class must come first in the key | R17 §5.1 |
| S3 versioning keeps deleted or overwritten objects recoverable; compliance-mode Object Lock can't be deleted even by the root user | R17 §5.1 |
| Laravel for Rust has models with compile-time typed columns, relationships and scopes; there is no Eloquent | [S-023, S-024](../sources/SOURCE-REGISTER.md); REPLAN §2 |
| Its support for row-level security, triggers and restricted database users in migrations was not found on the pages read | REPLAN §2; OQ-034 |

## 6. Technical Analysis

### 6.1 Accounts and companies *(D-124; FEATURES Stage 1)*

| Glossary term | Table | Key rules |
|---|---|---|
| Company | `companies` | Status (active, suspended, exiting) and settings (D-033, D-058). Our staff create companies; no public sign-up yet (D-124) |
| — | `users` | One row per person across all companies; login email unique; password hash; email verified. **No company column** |
| — | `user_mfa_methods` | Authenticator app or passkey; never SMS (D-058) |
| Company membership | `company_memberships` | One per user per company; status (invited, active, deactivated) |
| — | `invitations` | Company, email, roles, hashed token, expiry (F1.2) |
| — | `roles`, `role_abilities`, `membership_roles` | Abilities `use`, `download`, `export`, `admin` and Inbox reviewer, grouped into roles per company (D-054, D-092) |
| — | `sessions` | User, current company, last activity; 60 minutes idle, 12 hours total (D-058) |
| Security log | `security_events` | Ours, not the client's (D-060, D-102). The company is optional, because login comes before a company is chosen. Insert-only for the app |
| — | `staff_users` | Our staff, for the staff console only. They have no Company membership, so no document access (D-095, F1.13) *(Recommendation)* |

Rows in company tables that name a person (uploaded by, granted to, approved by) point at the **Company membership**, not the user. So a row can't name someone who isn't in that company. *(Recommendation)*

### 6.2 Documents and files *(D-075; R17 §2)*

| Glossary term | Table | Key rules |
|---|---|---|
| Inbox item / Capture record | `inbox_items`, `capture_records` | Seen only by the capturer and Inbox reviewers (D-092); review state; email headers kept in storage |
| — | `document_file_events` | File state per upload through the pipeline (R13 §4.1) |
| Document | `documents` | Folder, Document type, standard detail fields, `details` (JSONB), Trash marker |
| Document type | `document_types`, `document_type_fields` | Presets plus the company's own (D-024); field definitions validate `details` (D-071) |
| Version | `versions` | Write-once content; state (Draft, Official, Superseded, Withdrawn); at most one Official per Document; Revision label; "based on" |
| Original file | `original_files` | SHA-256; one per company per fingerprint (D-070); storage version ID |
| Derived file | `derived_files` | Kind and tool version; regenerable |
| — | `version_page_texts` | Per-page text for snippets (Section 13) |
| Paper original | `paper_originals` | Location and custodian (they change, so not on the Version) |
| Folder / access | `folders`, `folder_grants` | Parent pointer plus `acl_folder_id`; Restricted and Confidential flags (D-053, D-055); grants to roles or memberships |
| Related document | `document_relations` | Labelled, e.g. "amends" (D-040) |
| — | `document_search_rows`, `document_identifiers` | Search table and identifier table (Section 13, D-066) |
| Activity log | `activity_events`, `activity_payloads`, `activity_seals` | As Section 09; no foreign keys |
| Fixity check | `fixity_checks` | Insert-only results (D-061) |
| — | `usage_counters` | Storage, OCR pages and daily search counts per company (D-067, D-097) |

The purge ledger is kept outside the database (D-084, D-100).

### 6.3 Details *(D-071)*

| Kind | Examples | Filtering at first |
|---|---|---|
| Standard (typed columns) | Document date, reference number, amount, expiry date, event date | Full: ranges, sorting |
| Type-specific (JSONB, validated per Document type) | Payee TIN, ATC, permit number, bond amount | Exact value only, through a GIN index on `details` *(Recommendation)*; ranges later (F9.10) |

### 6.4 Contacts, Projects and Links *(D-019, D-069, D-120; FEATURES Stage 6)*

| Glossary term | Table | Key rules |
|---|---|---|
| Contact | `contacts`, `contact_people` | Name, kind (client, supplier, person, agency), TIN, address, contact persons; "deleted" marker (F6.1) |
| Project | `projects` | Name, code, optional Contact, status, dates; "deleted" marker. Industry packs rename it Matter, Case, Job or Loan (F6.2) |
| Link | `document_links` | One Document and **exactly one** Contact or Project; link type; who and when |
| — | `link_types` | Company-defined labels ("contract of", "receipt for"); for Contacts, Projects or both; a Link gives no access (D-184) |

**Rules:**
- **Real foreign keys.** A Link has one column for a Contact and one for a Project, and a check that exactly one is filled. Both use composite company keys. There are no "record type + record ID" columns. *(Recommendation)*
- **Many-to-many, labelled.** One Document can be linked to several Contacts and Projects, and one Contact or Project to many Documents, without copies (D-019). The same Document, target and link type can't be linked twice.
- **Deleted Contact or Project** (D-069, applied by D-120):
  - The delete is not blocked, and nothing moves to Trash.
  - The row stays as a hidden record with who deleted it and when. It disappears from lists and pickers.
  - Its Documents stay. Each Link stays, marked "Contact deleted" or "Project deleted", with who and when. This is logged in the Activity log.
  - The row is removed for good only at company exit or on a data-subject erasure, through the purge user (D-083, D-101). Erasure blanks the name (OQ-029).
- **Names are read live.** Contacts and Projects are our own rows, so a rename shows at once. No label snapshot, no events and no nightly reconciliation are needed.
- **Attach from a Contact or Project page.** The file passes every check and is filed directly with the type's default Folder and Official/Draft default, linked to that Contact or Project (D-113 rule, D-120). It shares one "filing intent" mechanism with document requests (F10.3).
- **Who sees them.** Folders alone grant access to Documents (D-093). A Contact or Project page shows only the Documents the viewer may open, with the same "no hints" rule (D-056). Who may see the Contact and Project lists is proposed in FEATURES F6.8 (**New**, confirmed when Stage 6 starts).
- **Missing documents.** A checklist per Contact or Project comes with document requests (F10.4). It replaces the Expenses report, which is dropped (D-072, D-120).

### 6.5 Database protections *(D-052, D-061, D-075, D-121)*

**Keys** *(D-075; R17 §2)*:
- Every company table carries `company_id` and a ULID key, with `UNIQUE (company_id, id)`.
- Child tables point at parents with `(company_id, parent_id)` foreign keys, so the database refuses cross-company references.
- Every other unique key on a company table also starts with `company_id` (Section 13 §6.5).
- Foreign keys don't cascade. Deleting is an application action that also writes the Activity log (D-060).
- How the ULID is stored (as a 16-byte `uuid` or as 26 characters) depends on the framework's typed models. **Open question** for the spike.

**One Official version** *(Recommendation, the PostgreSQL form of D-075)*:

```sql
CREATE UNIQUE INDEX versions_one_official
  ON versions (company_id, document_id)
  WHERE state = 'official';
```

This replaces the MySQL generated column. Marking a new Official version sets the old one to Superseded first, in the same transaction. **Working assumption:** the index is checked row by row, not at commit, so the order matters.

**Write-once** *(D-075, D-061, D-101)*:
- **Versions and Original files.** The app has no update path for their content. The web app's database role may update only the columns that legitimately change, such as the Version state. A trigger refuses any change to content columns as a backstop. *(Recommendation on the column grants)*
- **Log tables.** The web app may only insert and read. Triggers block updates and deletes from every role except the purge role. No role used by the app may empty a table.

**Row-level security** *(D-121; Recommendation on each policy)*:

| Tables | Policy |
|---|---|
| Every company table | Row's `company_id` equals the current company; forced, also checked on writes |
| `companies` | The web app sees only the current company; the staff console role sees the list, status and usage only |
| `company_memberships` | Rows of the current company, plus the signed-in user's own rows, so the company switcher works |
| `users` | The signed-in user, and users who share a membership in the current company |
| `invitations` | The current company; accepting an invitation finds it by its hashed token through one narrow database function |
| `security_events` | Insert only for the web app; read only by our ops role |

The current company and current user are set **per transaction** (Section 13 §6.5). With no company set, company tables return nothing.

**Folder tree:** a parent pointer plus `acl_folder_id` (D-075), walked with recursive queries where needed.

### 6.6 Storage layout and consistency *(D-070, D-073, D-075, D-100; R17 §5)*

The buckets and their versioning, lock and clean-up rules are in [Section 14](14-storage-and-server-requirements.md) §6.3.

**Rules:**
- Keys hold only random names, inside a random folder of the company's own (D-188): no file names, no fingerprints, no company names or IDs.
- **Object before row, row before delete.** A file is stored before its database row is written. Its bytes are deleted only after the commit that removes the last row pointing at them. A shared stored copy (D-070) is deleted only when no Version uses it.
- Moving a file from Quarantine to Originals can safely run twice.
- A **daily orphan sweep**, company by company, finds stored files with no row. It removes those older than 7 days, which can be brought back for 35 days, and stops and reports when one company has more than 100 (D-188).

### 6.7 Integrations: public API and webhooks later *(D-120; FEATURES Stage 15, F15.1–F15.3)*

The first stages connect to no outside system. Later:

| Feature | What it does |
|---|---|
| F15.1 Public API | Per-company API tokens with scopes; the same permissions and logs as the app |
| F15.2 Webhooks | Tell another system when a Document is filed, marked Official, withdrawn, and so on |
| F15.3 Integrations | Accounting and other business software link their records to Recordant through the API |

**What the data model prepares now** *(Recommendation)*:
- An optional **external reference** on Contacts and Projects (source system and its ID, unique per company), so an outside system can match its own records later.
- Webhooks will be sent from an **outbox table**, written in the same transaction as the change, like the search outbox (R16 §5.2).

Nothing else is built for integrations until Stage 15. This replaces the Officetul design: the linkable-record provider contract, the morph map, Documents panels inside other apps, and events both ways (parts of D-075 that lapsed with D-115).

## 7. Alternatives and Trade-offs

| Question | Options | Choice |
|---|---|---|
| Contact or Project deleted | Trash the Documents (Odoo) / block the delete (Frappe) / **keep and flag** | Keep and flag (D-069): real bills must not vanish, and duplicates must still be fixable |
| Link targets | "Record type + ID" columns / **one column per target with a check** / a link table per target | One column per target: real foreign keys, only two target types *(Recommendation)* |
| Users | A separate login per company / **one login, many memberships** | One login (D-124): accounting firms work for many companies |
| Custom details | A column per field / attribute rows / **JSONB validated per type** | JSONB (D-071): works in one table for all companies; exact filters now, ranges later |
| One Official version | Trigger only / generated column / **partial unique index** | Partial unique index: PostgreSQL's direct form of the D-075 rule *(Recommendation)* |
| Duplicate bytes | Copy per Document / **one per company** / one across companies | One per company (D-070): saves space without revealing that two companies hold the same file |
| Original file protection | **Versioning only** / object lock | Versioning (D-073): lawful deletion stays possible; lock with legal hold comes with retention (F11.2) |
| Folder tree | Closure table / nested set / **parent pointer + access shortcut** | Parent pointer: simplest, and recursive queries cover the rest |

## 8. Recommendation

Adopt §6 as the data model for Stages 1–6. Prove the composite keys, the partial unique index, the write-once triggers, the database roles and row-level security in the spike (D-122 items 5 and 6) before building on them.

## 9. Cost and Operational Implications

- **Size (Estimate):** at 100 companies × 50,000 Documents, about 35 GB of core tables, about 9.5 TB of originals and about 4 TB of derived files. Accounts, Contacts and Projects add little. Year 1 is a small fraction of that.
- **Versioning** keeps deleted or overwritten originals for 35 days, costing storage for those extra copies (Section 14).
- **We build more ourselves:** login, memberships, roles, Contacts and Projects were Officetul's (RK-89).

## 10. Risks and Limitations

Section 19 is the single home for risks (D-110c).

| ID | Risk | Mitigation |
|---|---|---|
| RK-53 | **Bulk deletes skip the "deleted" marker** on Links | Contacts and Projects are only soft-deleted; foreign keys refuse a hard delete while Links exist |
| RK-54 | **"Permanently deleted" file still exists** because another Document shares it | Sharing only within one company (D-070); certified deletion reports shared copies (F11.3) |
| RK-55 | **Contact names and Link labels name people** and outlive an erasure request | Blank the name on erasure; lawyer question OQ-029 |
| RK-87 | **The framework can't express** composite keys, triggers, roles or row-level security | Spike items 5 and 6 (D-122) |
| RK-89 | **Wider scope we now own:** accounts, memberships, Contacts and Projects | Invite-only accounts first (D-124) |
| — | **A person in several companies** sees one company's data while working in another | One company per request; membership-based references; the isolation suite includes a user in two companies *(New; for Section 19)* |

RK-51 (Officetul's key types and module layout) and RK-52 (the morph map) no longer apply (D-115).

## 11–12. Questions and Decisions

Grilling Round 12, Q6–Q8, Q10 and Q12; Round 17 Q4 (D-120), Q5 (D-121) and Q8 (D-124).

## 13. Confirmed Decisions

| ID | Decision |
|---|---|
| D-019 | Many-to-many labelled Links, without copies |
| D-069 | Deleted linked record: Documents stay; Link marked "deleted". Applied to Contacts and Projects by D-120 |
| D-070 | One stored copy per company per file; never across companies |
| D-071 | Standard details typed; type-specific details filter by exact value at first |
| D-073 | Storage versioning for originals (window 35 days, D-098c); no object lock on originals |
| D-075 | Technical defaults: ULID keys, composite company keys, one Official version, write-once, folder tree, storage classes, "object before row". The Officetul-specific parts lapse with D-115; the Official-version index changes with D-121 |
| D-093 | Folders alone grant access; "Grants view" on link types comes later |
| D-113 | Attaching from a record page files directly. Applied to Contacts and Projects by D-120 |
| D-120 | Links point to built-in Contacts and Projects; the expenses report (D-072) is dropped |
| D-121 | PostgreSQL; row-level security behind the company guard |
| D-124 | Invite-only accounts; one user in several companies, one company per request |

## 14. Open Questions

- OQ-029: Contact names and Link labels that name people, and erasure.
- OQ-034: can the framework's typed models use composite keys and composite foreign keys? How is a ULID stored? Can migrations create triggers, roles and row-level security policies?
- When a company admin invites an email that already has a Recordant login, what does the admin see? *(Recommendation: the same message either way, so nothing hints that the person uses Recordant elsewhere.)*
- What may a company admin see about a user's other companies? *(Recommendation: nothing.)*
- Who may see the Contact and Project lists (FEATURES F6.8, **New**)?
- Does the chosen storage support versioning and lifecycle rules like S3? (Hosting, D-125; Section 14.)

## 15. Dependencies

Depends on D-019, D-020, D-035 to D-043, D-046, D-047, D-052 to D-061, D-093, D-113, D-120, D-121 and D-124. Feeds Section 14 (storage sizing), Section 15 (backup and restore), Section 17 (scope), Section 20 (architecture), and FEATURES Stages 1, 2, 3 and 6.

## 16. Sources

R17 (50 sources, accessed 2026-10-20), especially the PostgreSQL manual pages on partial indexes, row security and transactional DDL, the Odoo and Frappe documentation and source, and the AWS S3 documentation; R15 §1.4; R16 §5.2. Laravel for Rust pages S-023 and S-024 (accessed 2026-12-09).

## 17. Next Steps

- [x] Link behaviour on deletion agreed (D-069), applied to Contacts and Projects (D-120)
- [x] Stored-copy and details rules agreed (D-070, D-071)
- [x] File protection agreed (D-073)
- [x] Link targets, database and accounts agreed (D-120, D-121, D-124)
- [ ] Spike items 5 and 6: keys, triggers, roles, row-level security, two-company test (D-122)
- [ ] Data-model specification for Stage 1, with final table names