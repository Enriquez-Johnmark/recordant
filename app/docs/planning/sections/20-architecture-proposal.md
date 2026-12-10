# 20 — Architecture Proposal

## 1. Purpose

Show **how Recordant is put together**: its parts, how files and requests flow, where everything runs, and the few hard-to-reverse choices, recorded as ADRs in [`docs/adr/`](../docs/adr/README.md). It brings together the confirmed decisions up to D-128 and the build stages in [FEATURES.md](../FEATURES.md). It adds no new product scope.

## 2. Status

**Owner agreed (Round 17, D-116, D-119 to D-122, D-124, D-125), 2026-12-09.** Rewritten for the standalone app (D-115, D-116).

- The earlier version (Round 15, 2026-10-21, source [R21](../research/R21-architecture-proposal.md)) described a module inside the Officetul ERP. That agreement was cancelled (D-115). What changed is listed in [REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md) and [ADR 0007](../docs/adr/0007-standalone-app-on-laravel-for-rust.md).
- The Round 15 architecture decisions still stand (D-099 to D-103, D-110f). Only the wording that tied them to Officetul changes.
- Items labelled **Recommendation** are new detail from this rewrite. They are not yet approved.
- Several framework capabilities are **Open questions until the spike** (§7). The design does not depend on them being built in: where the framework lacks one, a maintained Rust library or our own code fills the gap, or the owner chooses the fallback (D-122).
- The diagrams have not been rendered, so the mermaid syntax is unchecked.

## 3. Executive Summary

- **One standalone modular monolith.** Recordant is its own web app with its own codebase, database, login, users and companies (D-115). It is built on **Laravel for Rust** with Inertia, React, TypeScript, Tailwind and shadcn/ui (D-116, D-119, D-129). *(Verified fact)*
- **The spike comes first.** The framework is beta (0.x). Before the build, a spike must pass six criteria (D-122). If it fails, the owner chooses the fallback: Laravel (PHP) with the same Inertia React pages. *(Verified fact)*
- **PostgreSQL** is the database (D-121): row-level security (RLS) as a second layer behind the fail-closed company guard; full-text search behind the same search port (D-064); `timestamptz` times. *(Verified fact)*
- **We own accounts now.** Login, MFA, sessions, companies, memberships, roles and the staff console are built by us. Accounts are invite-only at first. One user may belong to several companies; every request works in one (D-124). *(Verified fact)*
- **Links point to built-in Contacts and Projects** (D-120). *(Verified fact)*
- **Two pieces run outside the web servers:** a dedicated **processing server** that reads untrusted files in isolated, network-less containers (D-051, D-077, D-099), and **S3-compatible object storage** in six classes: quarantine, originals, derived, exports, digests and ledger (D-075, D-100). *(Verified fact)*
- **Fail closed everywhere:**
  - no company known → error (D-052), and RLS returns no rows (D-121);
  - no clean scan → no Inbox item (D-047);
  - no log entry → no download (D-060);
  - no access → no hint in search (D-056). *(Verified fact)*
- **Integrity has three layers:** write-once Original files with SHA-256 (D-046, D-075); a hash-chained Activity log with a daily Log digest in locked storage (D-061); Fixity checks (D-061). *(Verified fact)*
- **Recovery has three layers:** Original-file versioning for 35 days (D-073, D-098c); point-in-time database restore (D-081); locked backups in a second region, with a purge ledger and restore marker (D-080, D-084, D-100). *(Verified fact)*
- **Hosting is provider-neutral** (D-125). No provider is chosen. The requirements stand. *(Verified fact)*
- **Module boundaries** are enforced by Rust crate and module visibility plus tests. *(Recommendation)*

---

## 4–10. Architecture

### 1. Context diagram

Who and what Recordant talks to. Solid lines are Stages 0–8. Dotted lines come later.

```mermaid
flowchart LR
  U["Company users<br/>capturers, Inbox reviewers,<br/>Folder grant holders, company admins"]
  STAFF["Our staff<br/>staff console, on-call (D-087, D-095)"]
  CP["Copier / scanner<br/>(scan-to-email, Stage 10)"]
  subgraph PR["Primary region — provider chosen later (D-125)"]
    APP["Recordant web app<br/>Laravel for Rust + Inertia React"]
    PROC["Processing server<br/>isolated tool containers<br/>(D-051, D-077, D-099)"]
    DB[("Managed PostgreSQL<br/>RLS, point-in-time restore (D-121)")]
    BQ[("quarantine")]
    BO[("originals · derived · exports<br/>originals versioned 35 days")]
    BG[("digests · ledger<br/>locked (D-061, D-100)")]
    MAIL["Email service"]
    INB["Inbound email (Stage 10)"]
  end
  DL["Download domain via CDN<br/>(D-103, D-119)"]
  subgraph T2["Second region, separate backup account (D-080)"]
    VAULT[("Locked backup vault<br/>database + Original files")]
    GR[("Locked replicas<br/>digests, ledger")]
  end
  MON["Monitoring and alerts"]

  U -- "HTTPS, login + MFA" --> APP
  STAFF -- "staff console, MFA" --> APP
  U -- "upload parts (presigned)" --> BQ
  U -- "short-lived download / preview" --> DL
  DL --> BO
  CP -. "email" .-> INB
  INB -. "raw message" .-> BQ
  APP <--> DB
  APP --> MAIL
  APP -- "jobs via queue" --> PROC
  PROC <--> BQ
  PROC --> BO
  PROC <--> DB
  APP --> BG
  DB -. "daily copy" .-> VAULT
  BO -. "daily copy of originals" .-> VAULT
  BG -. "replication" .-> GR
  APP & PROC --> MON
  MON --> STAFF
```

| Actor or system | Role | Label |
|---|---|---|
| Company users | Capture, file, search, view and download within their Access levels; company admins run settings, users and the Activity page | Verified fact (D-053, D-054, D-092) |
| Our staff | Create companies and first admins (D-124); on-call, restores, export and exit jobs; **no access to document content** | Verified fact (D-087, D-095, D-128) |
| Processing server | Hash, validate, scan, convert, preview and OCR | Verified fact (D-051, D-077, D-099) |
| Managed PostgreSQL | Recordant's own database, with RLS and point-in-time restore | Verified fact (D-121, D-125) |
| Object storage | Six classes, random-ID keys, versioning, lifecycle rules, compliance-mode lock | Verified fact (D-075, D-100, D-125) |
| Email service | Sends invitations, password resets and notifications. Officetul used to provide this. Chosen with hosting | Recommendation |
| Inbound email | Scan-to-email in Stage 10; writes to quarantine only | Verified fact (D-094) |
| Backup account, second region | Locked vault and the replicated digests and ledger | Verified fact (D-080, D-100) |
| Monitoring | Errors, uptime, queues, scanner, fixity, chain, digest and backup jobs, alerts to two on-call phones | Verified fact (D-087); tools Recommendation |

---

### 2. Container and component view

#### 2.1 Diagram

```mermaid
flowchart TB
  ACC["Accounts<br/>login, MFA, sessions, companies, memberships,<br/>roles, staff console, Security log (D-058, D-124)"]
  GUARD["Company context and guard (D-052)<br/>every request, job and command;<br/>sets the RLS company per transaction (D-121)"]
  subgraph DOCS["Document modules — one Cargo workspace, one build"]
    CAP["Capture / Inbox"]
    PIPE["File pipeline"]
    DV["Documents and Versions"]
    FA["Folders and Access"]
    CPJ["Contacts and Projects"]
    LNK["Links"]
    SRCH["Search port<br/>+ PostgreSQL adapter"]
    ADM["Admin, export, exit, ledger"]
    FIX["Fixity"]
    ALOG["Activity log<br/>writer · sealer · verifier"]
  end
  ACC --> GUARD --> DOCS
  CAP --> PIPE --> DV
  LNK --> CPJ
  DV & FA & LNK --> SRCH
  CAP & DV & FA & CPJ & LNK & PIPE & FIX & ADM --> ALOG
```

#### 2.2 What each component owns *(Verified fact for the rules; Recommendation for the split and the table names, which Section 16 fixes)*

| Component | Owns (tables / storage) | Does | Decisions |
|---|---|---|---|
| **Accounts** | `users`, `companies`, `company_memberships`, `invitations`, MFA factors, sessions, `roles`, `security_events` | Invite-only sign-up, login, MFA, sessions, company switcher, roles and abilities, staff console, Security log and its off-database copy | D-054, D-058, D-060, D-095, D-102, D-124 |
| **Capture / Inbox** | `inbox_items` (state, `filing_intent`), `capture_records` | Upload signing, Inbox review, filing as Official record or Draft, duplicate warning, rejected-item clean-up after 30 days | D-036, D-042, D-092, D-112 |
| **Documents and Versions** | `documents`, `versions`, `original_files`, `derived_files`, `paper_originals`, `document_types` | Version states, one Official version per Document (unique index), write-once content (trigger), Trash, permanent delete with reason category | D-035–D-043, D-070, D-071, D-075, D-082 |
| **Folders and Access** | `folders` (parent pointer + `acl_folder_id`, Restricted, Confidential), `folder_grants` | View / Contribute / Manage, "Why can I see this?" and "Who can see this?" | D-053, D-055, D-093, D-098a |
| **Contacts and Projects** | `contacts`, `projects` | Light records with CSV import for Contacts; soft delete so Links survive | D-120 |
| **Links** | `document_links`, `link_types` | Labelled links from a Document to a Contact or Project; "deleted" marker; Documents panel on Contact and Project pages | D-019, D-069, D-113, D-120 |
| **Search port + PostgreSQL adapter** | Search table (one row per searchable Version, with a `tsvector` and GIN index), `version_page_texts`, `document_identifiers`, daily search counters | `search(query, viewer)`; one filtered query for hits, totals and facets; snippets only for the returned page | D-056, D-064–D-068, D-121 |
| **File pipeline orchestrator** | File state per upload; quarantine, originals and derived buckets | Validate → hash → scan → promote → previews / OCR; held, infected and encrypted cases | D-044–D-049, D-051, D-099 |
| **Activity log** | `activity_events`, `activity_payloads` (redactable), `activity_seals`; digests bucket | Writes in the same transaction as the change; seals the per-company chain; daily Log digest; nightly verifier | D-060–D-063, D-084 |
| **Fixity scheduler** | `fixity_checks` (insert-only) | Checks on arrival and every move; 1/90 of each company's files each night; nightly random sample | D-061 |
| **Admin, export, exit** | Exports bucket; ledger bucket; usage meters | Company settings, user admin, staff-run export, exit job and certificate, purge ledger, restore marker, storage and OCR-page meters (shown, not enforced) | D-033, D-083, D-084, D-090, D-097, D-100, D-101 |

#### 2.3 Module boundaries *(Recommendation)*

The old design let other Officetul apps call a public PHP namespace, and Pest architecture tests guarded it. Neither exists now (ADR 0007). Recordant has no other apps, but the modules above still need walls.

- Each module is a **Rust crate** in one Cargo workspace, or at least a Rust module. It exposes a small public API (`pub`) and keeps its tables, queries and helpers private (`pub(crate)`). The compiler then refuses calls into another module's internals.
- Only the database layer opens a company-scoped transaction. Modules receive a company context value from it; they can't create one.
- Tests and CI checks cover what the compiler can't:
  - no raw SQL outside an allow-listed database module;
  - every company table has RLS enabled and forced, with a policy (a migration test reads the catalog);
  - every company table carries the company column and composite keys;
  - every route is in the two-company sweep (D-052).
- **Open question:** whether the framework's model layer works with models split across crates. The spike checks it. If not, Rust modules with `pub(crate)` in one crate, plus the same tests, are enough.

#### 2.4 The company guard and row-level security *(Verified fact D-052, D-121; detail Recommendation)*

Two layers. Either one alone should stop a leak.

**Layer 1 — the guard in code:**
- A request finds the user's **current company** from the session and checks the membership on every request. No membership → 404 (a removed member loses access at once).
- Every query on a company table needs the company context. A query without it throws. Where the framework's typed scopes allow, it should not compile.
- On create, the company comes from the context, never from user input.
- Jobs carry the company ID, set the context per job and clear it after. Scheduled commands loop company by company.
- Code that must cross companies (exit, restore, ops reports) uses one logged escape, `run_as_system`. It still sets the company for each step.
- Another company's ID returns **404**.

**Layer 2 — PostgreSQL (D-121):**
- Each transaction sets the company (for example `SET LOCAL app.company_id`). Every company table has an RLS policy that compares its company column to that setting.
- If the setting is missing, the policy matches **no rows** and refuses inserts. The database fails closed too.
- RLS is **forced** on every company table. The web and pipeline database users don't own the tables and can't bypass RLS. Only the migration and purge users can.
- `SET LOCAL` ends with the transaction, so a pooled connection can't carry one company's setting into the next request. A test proves it.

**Database backstop that stays (D-075):** ULID keys; `UNIQUE (company, id)` on parents; `(company, parent_id)` foreign keys on children, so no row can point at another company's row. D-075 calls the column `tenant_id`. Renaming it `company_id` to match the glossary is a Recommendation for Section 16.

**Open question until the spike (criterion 5):** whether the framework's migrations and connection handling allow RLS policies, `SET LOCAL` per transaction, triggers and separate database users.

#### 2.5 Accounts and companies *(Verified fact D-058, D-095, D-124; detail Recommendation)*

- **Invite-only (D-124).** Our staff create each company and its first admin in the staff console. Company admins invite users by email. Invitations expire. Self-sign-up and online payment come in Stage 15.
- **Login:** email and password, email verification, password reset, lockout after repeated failures. The framework provides login, registration and email verification (S-023). *(Verified fact)*
- **MFA (D-058):** authenticator app or passkey, never SMS. Required for company admins and our staff; a company switch requires it for everyone.
  - **Open question until the spike:** MFA and passkeys were not found on the framework's pages. Criterion 4 proves authenticator-app MFA. Passkeys are checked separately (§11).
- **Sessions:** 60 minutes idle, 12 hours total; companies may shorten the idle time. Password re-entry before permanent delete, access changes, export and approving support access.
- **Several companies per user (D-124):**
  - one login, one membership per company, with its own roles and Folder grants;
  - switching company regenerates the session and clears cached permissions;
  - switching into a company that requires MFA asks for it if this session hasn't passed it;
  - the Inbox, grants, search and logs are always those of the current company.
- **Staff console:** create and suspend companies, see usage. It never shows document content (D-095). Staff accounts need MFA. Every staff action goes to the Security log.
- **Security log:** ours now (D-128). Logins, MFA, refused access and later support access. Each entry is copied within about a minute to append-only storage outside the database, kept 2 years (D-102).

#### 2.6 Contacts, Projects and Links *(Verified fact D-120; detail Recommendation)*

- **Contacts** (clients, suppliers, people, agencies) and **Projects** (called Matters, Cases, Jobs or Loans by industry pack) are company tables like any other: guard, RLS and composite keys.
- A **Link** joins a Document to one Contact or one Project, with a label from `link_types` (D-019). The link row has two typed foreign keys, `contact_id` and `project_id`, with a check that exactly one is set. Both keys include the company. This replaces the old morph map (D-075).
- Deleting a Contact or Project keeps its Documents and Links. The record is soft-deleted and the Link shows "deleted" (who, when), logged (D-069 rule).
- Attaching from a Contact or Project page files the Document directly after the checks, not through the Inbox (D-113 rule, flow 3.d).
- Links grant no access. Folders alone grant access (D-093, ADR 0006).
- Other systems connect later through the public API (Stage 15).

---

### 3. Key flows

#### 3.a Browser upload to filing *(D-046, D-047, D-051, D-092, D-099)*

```mermaid
sequenceDiagram
  autonumber
  actor U as Capturer
  participant W as Recordant web
  participant Q as quarantine bucket
  participant P as Pipeline worker (processing server)
  participant T as Tool containers (no network)
  participant O as originals / derived buckets
  participant DB as PostgreSQL
  U->>W: Ask to upload (name, size, type)
  W->>W: Guard sets company. Size ≤ 1 GB, type on allowlist (D-044, D-045)
  W->>DB: Insert inbox_item (upload_pending) + Capture record
  W-->>U: Presigned part URLs, 5 minutes, random key
  U->>Q: Upload parts (resumable, per-part checksum)
  U->>W: Complete
  W->>Q: Complete multipart, check size
  W->>DB: State received, queue validate-and-hash (unique key)
  P->>Q: Stream object once
  P->>T: Real type, parse test, pixel and archive limits
  P->>P: SHA-256 computed by our worker (D-046)
  P->>T: ClamAV with hardened limits
  alt infected
    P->>DB: State infected, verdict + fingerprint logged
    Note over P,Q: Held in quarantine 30 days, then deleted (D-047)
  else scanner down or timeout
    P->>DB: Retry, alert at 15 min. Never released by timer
  else clean
    P->>O: Copy to originals (object first)
    P->>O: Re-read and re-hash (fixity on move, D-061)
    P->>DB: One transaction: original_files row (sha256, object version)<br/>+ state clean + Activity log event
    P->>Q: Delete quarantine copy (row before delete)
    P->>T: Page-image previews, OCRmyPDF/Tesseract eng+fil
    P->>O: Derived files (object before row)
    P->>DB: derived_files rows, page text. State ready
  end
  W-->>U: Inbox item visible only to the capturer<br/>and Inbox reviewers (D-092)
  U->>W: File it: Folder, Document type, Official record or Draft (D-036)
  W->>DB: Duplicate check in this company only (D-042, D-056)
  W->>DB: One transaction: Document + v1 + search row + Activity log event
```

**Notes:**
- Steps 4–7 depend on resumable multipart upload to S3-compatible storage. That is **spike criterion 1**. If the framework's storage lacks it, a maintained Rust S3 client signs the parts. *(Open question until the spike)*
- A processing failure leaves the Original file downloadable without a preview.
- Password-protected files are held until a company admin accepts the risk (D-048).
- A duplicate in a Folder the uploader can't see is flagged to that Folder's Manage holders, never to the uploader (D-056).

#### 3.b Search with the access filter inside the query *(D-056, D-064–D-067, D-121)*

```mermaid
sequenceDiagram
  autonumber
  actor U as User
  participant W as Search page
  participant S as Search port
  participant DB as PostgreSQL
  U->>W: Search "meralco 2307"
  W->>W: Guard sets company, else error (D-052). Role ability use
  W->>S: search(query, viewer)
  S->>S: Parse: words, type filters (2307, OR), identifiers (D-066)
  S->>DB: ONE query: full-text match on the search table (GIN index)<br/>JOIN folders via acl_folder_id, JOIN folder_grants for this user and roles<br/>company = context (and RLS), not in Trash,<br/>Version kind allowed by Access level (D-065),<br/>Confidential rule (D-055), identifier lookup
  DB-->>S: Page of Document IDs + exact total + facets (same filtered query)
  S->>DB: version_page_texts for these IDs only
  S-->>W: Hits with snippets and page numbers
  W->>DB: Add 1 to the daily search count. No terms stored (D-067)
  W-->>U: Results. Cache-Control private, no-store
```

**Notes:**
- RLS filters the company a second time. It doesn't replace the Folder filter, which stays in the query.
- An empty result looks the same whether nothing matches or the matches are hidden (D-056, tested by D-068).
- A dedicated search engine can later fit behind the same port, fed by an outbox. The switch triggers in D-064 stand (F16.1).

#### 3.c Download: "no log, no access" and the download domain *(D-054, D-060, D-103)*

```mermaid
sequenceDiagram
  autonumber
  actor U as User
  participant W as Recordant web
  participant DB as PostgreSQL
  participant DL as Download domain (CDN)
  participant O as originals bucket
  U->>W: Download Version
  W->>W: Guard + company-scoped lookup. Other company's ID gives 404
  W->>W: Policy: Access level allows this Version<br/>AND role ability download (D-054)
  alt no download ability
    W-->>U: Page-image preview only
  else allowed
    W->>DB: Insert Activity log event "downloaded" (IP, device)
    alt log write fails
      W-->>U: Refused. No log, no access (D-060)
    else logged
      W-->>U: Redirect to a signed URL, about 5 minutes, one object
      U->>DL: GET signed URL
      DL->>O: Fetch the object version
      DL-->>U: attachment, nosniff, CSP sandbox (D-103)
    end
  end
```

**Notes:**
- Previews follow the same path. Their log entries are grouped per user, per Version, per 10 minutes. They are served `private, no-store`.
- Signed URLs are never logged.
- The download domain is named after the brand (D-119, OQ-033). Whether the chosen CDN can add the two headers is a hosting requirement (D-103, D-125).

#### 3.d Attach from a Contact or Project page *(D-113, D-120)*

1. A user opens a Contact or Project page. Its Documents panel shows only linked Documents the viewer may open, with the same filter as search. The empty state is the same whether none are linked or none are visible (D-056).
2. The user attaches a file and chooses the Document type and link label. Recordant creates an Inbox item whose filing intent holds the type, its default Folder, its Official or Draft default (D-098h) and the Link.
3. The file is uploaded, validated, scanned and promoted as in flow 3.a. The panel shows "Checking file…".
4. On a clean verdict, an auto-file job re-checks at run time: the user still Contributes in the Folder, and the Contact or Project is not deleted.
5. If all checks pass, one transaction writes the Document, v1, the Link and the Activity log events. If not, the item stays in the Inbox for a person to file.

#### 3.e Restore with purge-ledger replay and restore marker *(D-079, D-084, D-085, D-100)*

```mermaid
sequenceDiagram
  autonumber
  actor OP as On-call (our staff)
  participant APP as Recordant
  participant DB as Managed PostgreSQL
  participant ST as originals bucket / backup vault
  participant L as Purge ledger (ledger bucket)
  participant G as Log digests (locked)
  OP->>APP: Freeze: maintenance mode, stop workers and scheduler,<br/>turn off outbound and inbound email
  OP->>DB: Point-in-time restore to time T as a NEW instance
  OP->>ST: Every original_files row: object present?<br/>Restore missing ones from versioning or the vault
  OP->>ST: Re-hash restored objects, write fixity_checks rows (D-061)
  OP->>APP: Orphan sweep, report only, never auto-delete
  OP->>L: Read entries after T (skip purges caused by our own bug)
  OP->>APP: Re-apply each deletion as the purge user (D-101)
  OP->>G: Verify each company's chain against the digests
  OP->>APP: Insert a restore marker per affected company
  OP->>APP: Reopen. Derived files regenerate in the background
  OP->>OP: Tell affected companies. Incident procedure decides on breach notice (D-032)
```

**Notes:**
- Lost Activity log entries are never rewritten or invented. The locked digests prove they existed (D-084).
- A restore for one company uses a side instance and an insert-if-absent copy-back through the guard. It is never an in-place rollback.
- The Security log's off-database copy (D-102) keeps evidence that the restore would otherwise erase.
- Targets: everyday incident 5 minutes / 4 business hours; disaster 24 hours / 2 business days (D-079). The disaster target is published only once infrastructure as code exists (F7.12).

---

### 4. Deployment view

The context diagram (§1) shows where each part runs. This table adds the isolation rules.

| Where | What runs | Isolation and notes | Label |
|---|---|---|---|
| **Web servers** | The Rust web process and light jobs. File bytes never pass through it; the request body limit stays small | No Inertia server-side rendering: every page is behind login | Verified fact (D-046); no SSR Recommendation |
| **Processing server** | Pipeline worker plus tool containers: ClamAV, Gotenberg/LibreOffice, Tika, Poppler, OCRmyPDF/Tesseract, libvips | Each tool unprivileged, read-only root, scratch wiped per job, CPU/memory/time limits, **no network** (D-051). The worker has its own environment file with no web secrets, a database user limited to pipeline tables, and the only storage role that can read quarantine (D-099) | Verified fact |
| **ClamAV updater** | Signature updates | The one container with outbound access, only to the signature mirror; alert when signatures are over 24 h old | Verified fact (D-110f) |
| **Managed PostgreSQL** | All Recordant tables | Database users: web app, pipeline worker, migrations, purge (D-061, D-099, D-101). Web and pipeline users can't bypass RLS and may only insert and read log rows | Verified fact (D-121); user list Recommendation |
| **Object storage** | Six classes; keys hold random IDs only | Web role can't read quarantine. Originals versioned 35 days, no Object Lock (D-073, D-098c). Digests compliance-locked 10 years (D-062). Ledger locked at least 120 days (D-100) | Verified fact |
| **Backup account, second region** | Daily copies of the database and Original files; locked replicas of digests and ledger | Own root login with MFA held by two people; own keys; no standing access from the main account. Not backed up: Derived files, quarantine, exports (D-080). The copy mechanism depends on the provider (D-125) | Verified fact (D-080); controls Recommendation |
| **CDN / download domain** | Signed downloads and previews | Separate registrable domain, no shared cookies, caching off, `nosniff` and CSP `sandbox` (D-103) | Verified fact |
| **Network** | TLS everywhere; the processing server has no public inbound ports; the database is reachable only from web servers and the processing server | | Recommendation (D-059 for TLS) |

**Hosting requirements (D-125).** Any provider chosen must offer: S3-compatible storage with multipart upload, versioning, lifecycle rules and compliance-mode object lock; managed PostgreSQL with point-in-time restore; a server for the isolated processing tools; a CDN that can add response headers; locked backups in a second region under a separate account. The framework recommends Laravel Cloud (S-023). It is assessed against these requirements only when hosting is chosen (OQ-035). *(Verified fact for the requirements; Open question for any provider)*

**Sizing** *(Estimate, carried from R18 §1.1):* the processing server needs about 8.5–10.5 GB of RAM at pilot and year 1, so 16 GB is the planning size (D-077). At growth it splits into an intake server and an OCR server.

**Environments.** No separate pilot environment. Our own pilot runs on the live app with only our company switched on, after the isolation suite passes (D-127).

---

### 5. Cross-cutting concerns

| Concern | Design | Decisions | Where enforced |
|---|---|---|---|
| **Company isolation** | Fail-closed guard; RLS as second layer; composite company keys; ULIDs; 404 for other companies' IDs; logged `run_as_system`; membership checked on every request | D-052, D-075, D-121, D-124 | Company context, RLS policies, database keys, module tests (§2.3), two-company suite that **blocks release**; manual check before each pilot |
| **Authentication** | Own login, invitations, MFA (authenticator or passkey, no SMS), 60 min idle / 12 h sessions, password re-entry for sensitive actions | D-058, D-124 | Accounts module. MFA and passkeys are an **Open question until the spike** |
| **Authorisation** | Layer 1, role abilities: use, download, export, admin, Inbox reviewer. Layer 2, Folder grants: View, Contribute, Manage; Restricted and Confidential folders. **Folders alone grant access**; Links grant nothing; no per-Document permissions. Permission is re-checked when a job runs | D-053–D-055, D-092, D-093 | Policies on every lookup; one visibility function for lists, search, panels and the log |
| **No hints** | Results, counts, facets, snippets, panels, previews and the Activity log come only from the viewer's permitted set; identical empty states | D-056, D-067, D-068 | Search port contract tests; "list equals detail" test |
| **Logging and integrity** | Activity log (company) and Security log (ours); same transaction as the change; insert-only grants plus blocking triggers; per-company hash chain; daily Log digest under compliance lock; nightly verifier; redactable payload; no content or search terms | D-060–D-063, D-084, D-101, D-102 | Own log writer, `activity_seals`, digests bucket, verifier alerts. Triggers and DB users: **spike criterion 5** |
| **File integrity** | SHA-256 by our worker; write-once Versions; Fixity checks on arrival, every move, a rolling 90 days and a nightly sample | D-046, D-061, D-075 | Pipeline, `fixity_checks`, alerts treated as incidents |
| **Download safety** | Forced download, `nosniff`, CSP `sandbox`, signed URLs of about 5 minutes on a separate domain; page-image previews only; `private, no-store` on logged-in responses | D-051, D-056, D-103 | Download handler; CDN rules |
| **Encryption** | Provider-key encryption for storage, database, backups and exports; TLS everywhere; no per-company keys | D-059 | Provider settings |
| **Secrets** | The app's encryption key and other secrets backed up outside the servers, reachable by two people; the pipeline worker gets its own environment file without web secrets; break-glass kit | D-087, D-099 | Runbook; secret store chosen with hosting |
| **Staff access** | No staff access to document content for the first client; screen-share only; no "log in as". Full Support-access workflow before the second client | D-057, D-095, D-109 | Staff console has no content routes; Security log |
| **Caches and live updates** | Cache keys carry the company; nothing logged-in is cached by the CDN. If broadcasting is used (Inbox count), channels are per company and user with a membership check | D-052, D-056 | Recommendation |
| **Observability** | Alerts on queue backlog, scanner down at 15 min, signatures over 24 h old, held files, fixity or chain failure, digest upload failure, clock drift over 1 s, backup failure; app logs keep IDs only, 30 days | D-047, D-061–D-063, D-087 | Monitoring tools chosen with hosting |
| **Company settings** | Per company: require MFA for everyone, shorter idle time, `ceb` OCR, link types, default Folders; usage meters shown, not enforced | D-049, D-058, D-097 | `companies` settings |
| **Idempotent jobs** | Unique job keys; job timeout below the retry window; at-least-once handlers; "object before row, row before delete" with a daily orphan sweep; jobs queued after commit | D-075 | Job wrapper; queue settings checked in the spike (criterion 2) |
| **Time** | Stored as `timestamptz` with microseconds in UTC; shown in Asia/Manila; chain order rather than clock order | D-063, D-121 | Time sync on every server, drift alert |
| **Data retention** | No automatic purge; Trash, then permanent delete by a company admin with a reason category; exit after 30 days of export; backups at most 120 days; digests 10 years | D-041, D-062, D-081–D-083 | Purge ledger (D-084, D-100) |
| **Framework and dependencies** | Framework version pinned after the spike; upgrades one release at a time with the full test suite; lock files committed; dependency audit in CI | D-122 | Pinning Verified fact; audit Recommendation |

---

### 6. Architecture-significant decisions

"Hard to reverse" means changing it later needs a data migration, a re-key or rework across many components, not just new code.

| # | Decision | IDs | Hard to reverse? | Why | ADR |
|---|---|---|---|---|---|
| 1 | Standalone app with its own database, login and companies, on Laravel for Rust with Inertia React | D-115, D-116 | **Yes** | Every module is built on it | [0007](../docs/adr/0007-standalone-app-on-laravel-for-rust.md) |
| 2 | Framework spike first; fallback Laravel (PHP) with the same Inertia React pages | D-122 | No, by design | The rules live in the database and the pages, so they carry over (§7.3) | — |
| 3 | Fail-closed company guard, composite company keys, ULIDs, plus RLS as a second layer | D-052, D-075, D-121 | **Yes** | Keys and policies are on every table | [0003](../docs/adr/0003-fail-closed-company-guard-and-composite-keys.md) |
| 4 | PostgreSQL; full-text search behind a port | D-064, D-121 | Engine: **yes**. Search engine: no, by design | The port keeps a later switch cheap | [0008](../docs/adr/0008-postgresql-with-row-level-security-and-full-text-search.md) |
| 5 | Hash-chained, insert-only Activity log with a locked daily digest | D-060–D-063, D-101 | **Yes** | Digests already written can't be changed | [0004](../docs/adr/0004-hash-chained-activity-log-with-locked-digest.md) |
| 6 | Locked backups in a separate account and second region, with a purge ledger and restore marker | D-080, D-081, D-084, D-100 | **Yes** | Compliance locks can't be shortened | [0005](../docs/adr/0005-locked-cross-region-backups-and-purge-ledger.md) |
| 7 | Folders alone grant access; no per-Document permissions | D-053, D-093 | Partly | Exceptions later touch the search query and panels | [0006](../docs/adr/0006-folders-only-access.md) |
| 8 | Users with memberships in several companies; invite-only at first | D-124 | **Yes** for the membership table | Roles and grants hang off memberships, not users | — |
| 9 | Links point to Contacts and Projects with typed, company-scoped foreign keys | D-120 | **Yes** for the link table shape | Replaces the morph map | — |
| 10 | Direct-to-storage resumable uploads; SHA-256 by our worker | D-046 | Moderately | Needs multipart-capable storage | — |
| 11 | Fail-closed scanning; isolated network-less tools; workers on the processing server | D-047, D-051, D-077, D-099 | No (operational) | Infrastructure can change without data migration | — |
| 12 | Class-first buckets, random-ID keys, versioned originals without Object Lock, one stored copy per company per file | D-070, D-073, D-075, D-100 | **Yes** | Key layout and lifecycle rules live on stored objects | — |
| 13 | Write-once Versions; one Official version per Document enforced by the database | D-038, D-075 | **Yes** | Schema-level rule | — |
| 14 | Provider-neutral hosting with fixed requirements | D-125 | Moderately, once chosen | Moving region means moving data and updating the addendum | — |
| 15 | Provider-key encryption; no per-company keys | D-059 | Moderately | Per-company keys later mean re-encrypting stored files | — |

---

### 7. The framework spike (D-122)

This replaces the old Officetul code review (D-013, superseded). It is Stage 0 in [FEATURES.md](../FEATURES.md) and the first architecture step. Nothing else is built until it ends.

#### 7.1 Pass criteria

| # | Criterion | Proves | Decisions | If the framework lacks it *(Recommendation)* |
|---|---|---|---|---|
| 1 | Resumable multipart upload direct to quarantine storage | Large files from flaky connections; web servers stay light | D-046 | A maintained Rust S3 client may fill the gap; if not, the criterion fails |
| 2 | A queue worker on a separate server with its own environment | Untrusted-file work is off the web servers, with no web secrets | D-099 | Fails: D-051 isolation depends on it |
| 3 | Inertia React pages, including the Inbox filing panel | The front end works as sketched | D-112, D-119 | Fails: the pages are the front end for either framework |
| 4 | Login with authenticator-app MFA and 60-minute idle sessions | Account security we now own | D-058, D-124 | A maintained Rust library may fill MFA; sessions must be native |
| 5 | PostgreSQL RLS, triggers, and an insert-only log database user, all created in migrations | The database backstops in §2.4 and ADR 0004 | D-061, D-101, D-121 | Plain SQL migrations may fill it; if the framework fights RLS per transaction, the criterion fails |
| 6 | A two-company isolation test in the parallel test suite | Isolation can block every release | D-052 | Fails: the release gate depends on it |

#### 7.2 Open until the spike *(Open question, OQ-034; risks RK-86, RK-87)*

Not found on the framework's pages read 2026-12-09 (S-023, S-024):
- MFA with an authenticator app, and passkeys;
- resumable multipart upload to S3-compatible storage;
- RLS support, `SET LOCAL` per transaction with pooled connections;
- database triggers and restricted database users in migrations;
- queue workers on a separate server with their own environment.

Also checked, though not pass criteria *(Recommendation)*: models split across crates (§2.3); queue priorities, so new captures are OCR'd before back-file scans (F4.6); job timeouts for long OCR runs.

#### 7.3 After the spike

- **Pass:** the spike report records pass or fail per criterion (F0.9). The framework version is pinned. Upgrades are deliberate, one release at a time, with the full test suite (D-122).
- **Fail:** the owner chooses the fallback, **Laravel (PHP) with the same Inertia React pages** (D-122).
- **What carries over to the fallback** *(Recommendation: design for it from day one)*:
  - the Inertia React pages and TypeScript types;
  - the PostgreSQL schema, RLS policies, triggers, grants and composite keys, written as plain SQL in migrations where possible;
  - the storage layout, the tool containers and the processing server;
  - the isolation test scenarios and search contract cases.
- **What is rewritten:** the server code (handlers, models, jobs).

---

## 11. Open Technical Questions

| # | Question | How it gets answered | Label |
|---|---|---|---|
| OT-1 | How long the pipeline takes to hash and scan a 1 GB file, and how much scratch disk the worker needs | Pipeline load test in Stage 3 | Open question |
| OT-2 | Job timeouts and retries for long OCR jobs on the framework's queue, without duplicate runs | Spike, then load test | Open question |
| OT-3 | Grouped view logging on an insert-only table: one row per user, Version and 10-minute window, with a unique key and `INSERT … ON CONFLICT DO NOTHING` | Prototype in Stage 5 | Recommendation |
| OT-4 | The cut-off for the daily Log digest (Manila midnight or UTC) and the sealer's lag | Technical default; stated in the verifier output | Open question |
| OT-5 | Which PostgreSQL text search configuration suits English, Filipino and Taglish, and how it splits `123-456-789-000`, `2550Q` and `OR#4521`. Likely `simple` (no stemming) plus the identifier table (D-066) | Search test (D-068) | Open question |
| OT-6 | Whether PostgreSQL trigram matching gives enough typo tolerance ("Meralko") before any search engine | Search test (D-068) | Open question |
| OT-7 | Snippets: `ts_headline` on the returned page's text, or our own code | Stage 4 prototype | Open question |
| OT-8 | Queue backend: the PostgreSQL database queue (no extra service) or Redis | Spike criterion 2; load test | Recommendation: database queue first |
| OT-9 | How the current company is carried: session only, or also in the URL so a user can work in two companies in two tabs | Stage 1 design | Open question |
| OT-10 | Passkeys: framework support or a maintained Rust library | Stage 1, after the spike proves authenticator MFA | Open question |
| OT-11 | The OCR text cap per Version | Benchmark throughput (D-050, D-098k) | Open question |
| OT-12 | Whether the tool images run on ARM servers | Image check before choosing server types | Open question |
| OT-13 | Second backup region and how the chosen provider makes locked cross-account copies | When hosting is chosen (D-125, OQ-030) | Open question |
| OT-14 | Table and column names (search table, file-event table, `tenant_id` or `company_id`) | Data-model spec; Section 16 wins | Recommendation |

## 12. Decisions taken in Round 17

- **D-115, D-116:** standalone app with its own codebase, database, login and companies, on Laravel for Rust with Inertia React.
- **D-119:** own app shell; download domain named after the brand.
- **D-120:** Contacts and Projects as link targets. The morph map and Officetul record providers are gone.
- **D-121:** PostgreSQL, RLS as a second layer, full-text search behind the port, `timestamptz`.
- **D-122:** framework spike first, six criteria, version pinning, fallback to Laravel (PHP).
- **D-124:** invite-only accounts; users in several companies.
- **D-125:** hosting deferred; provider-neutral design with fixed requirements.
- **D-127, D-128:** own pilot on the live app; the Security log and former Officetul platform work are ours.

The Round 15 decisions still stand: D-099 (workers on the processing server), D-100 (ledger bucket), D-101 (purge database user), D-102 (Security log copy), D-103 (download domain via CDN), D-110f (ClamAV updater).

## 13. Confirmed Decisions

The decisions in §12, plus every architecture-significant decision in §6. ADRs 0003 to 0008 record the hardest to reverse. ADRs 0001 and 0002 are superseded.

## 14. Open Questions

- §7.2 (what the spike must prove) and §11.
- [OPEN-QUESTIONS.md](../OPEN-QUESTIONS.md): OQ-030 (second region), OQ-033 (name and domains), OQ-034 (framework capabilities), OQ-035 (Laravel Cloud).
- Risks: RK-86 to RK-89 in [Section 19](19-risk-register.md).

## 15. Dependencies

Depends on Sections 06–19, [FEATURES.md](../FEATURES.md) and [REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md). Feeds Section 21 and the handoff (data-model specification, tickets, test plan).

## 16. Sources

- [REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md) and decisions D-115 to D-128 (2026-12-09).
- Laravel for Rust pages S-023 and S-024 in the [source register](../sources/SOURCE-REGISTER.md), read 2026-12-09.
- [R21](../research/R21-architecture-proposal.md) (2026-10-21) for the file pipeline, logging, storage and recovery design. Its Officetul parts no longer apply.

## 17. Next Steps

- [x] Architecture agreed by the owner (Round 15: D-099 to D-103; Round 17: D-116, D-119 to D-122, D-124, D-125)
- [ ] Run the framework spike and write its report (D-122, Stage 0)
- [ ] Owner decides: go on, or fall back to Laravel (PHP)
- [ ] Pin the framework version; record module boundaries and any spike changes in an ADR
- [ ] Section 16 fixes table and column names, including the company column
- [ ] Render and check the diagrams
