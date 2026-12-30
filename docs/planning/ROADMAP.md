# Recordant — Roadmap and Work Items

**Status:** written 2026-12-10 from [FEATURES.md](FEATURES.md) (the agreed scope, D-126), [Section 21](sections/21-implementation-roadmap.md) (stage order, gates, company tasks), [Section 17](sections/17-mvp-scope-and-prioritisation.md) (gate checklists) and the [spike report](../spike/report/SPIKE-REPORT.md). This file is the **work tracker**: every piece of work to build Recordant from zero to final is a work item here, with its features, decisions, dependencies, scope and acceptance criteria.

There are **no dates and no effort sizes** (D-123). Order comes from stages, gates and dependencies only.

---

## Contents

1. [How to read this roadmap](#1-how-to-read-this-roadmap)
2. [Rules that apply to every work item](#2-rules-that-apply-to-every-work-item)
3. [Stages and gates at a glance](#3-stages-and-gates-at-a-glance)
4. [Dependency map](#4-dependency-map)
5. [Decisions waiting for the owner](#5-decisions-waiting-for-the-owner)
6. [Work-item index](#6-work-item-index)
7. [Work items, Stages 0–8 (to the first external client)](#7-work-items-stages-08-to-the-first-external-client)
8. [Work items, Stages 9–16 (the rest of the product)](#8-work-items-stages-916-the-rest-of-the-product)
9. [Gate checklists](#9-gate-checklists)
10. [Company, legal and research tracks](#10-company-legal-and-research-tracks)
11. [Definition of done](#11-definition-of-done)
12. [Keeping this roadmap true](#12-keeping-this-roadmap-true)
13. [Quality and verification track](#13-quality-and-verification-track)

---

## 1. How to read this roadmap

### Identifiers

| Prefix | Meaning | Example |
|---|---|---|
| `F` | A feature in [FEATURES.md](FEATURES.md) | F3.11 Inbox |
| `W` | A **work item** in this file: a piece of work that delivers one or more features | W3.7 Inbox, filing and capture record |
| `G` | A gate | G-A own-company pilot |
| `CT` | A company or legal task (not developer work) | CT-01 NPC registration |
| `RS` | A research task | RS-01 government rules |
| `Q` | A quality and verification item (§13), running across all stages | Q5 Database verification |
| `PD` | A decision waiting for the owner | PD-01 go or fall back |
| `D`, `OQ`, `RK` | Decision, open question, risk, from [DECISION-LOG.md](DECISION-LOG.md), [OPEN-QUESTIONS.md](OPEN-QUESTIONS.md) and [Section 19](sections/19-risk-register.md) | D-052 |

A work item's number is `W<stage>.<n>`. Numbers are permanent: an item is never renumbered, and a retired item keeps its number. A new item takes the next free number in its stage. An item that turns out too large is split: the first part keeps the number, the rest take new numbers.

### Status values

| Status | Means | Evidence needed |
|---|---|---|
| **Done** | Every acceptance criterion is met | The commit on `main` and the passing test output |
| **Done (spike)** | Proven in the Stage 0 spike; the production build repeats it inside its own stage item | The [spike report](../spike/report/SPIKE-REPORT.md) |
| **Partly done** | Some criteria are met; the rest are listed on the item | What passed, and what is still open |
| **Pending** | Not finished. This includes not started and in progress | None |
| **Blocked** | Cannot move until something outside the item changes | The blocker: a `PD`, `CT`, `RS`, `OQ` or another `W` |

"Done" is never set from a claim alone. If a criterion could not be run, the item is not done.

### Fields of a work item

| Field | What belongs in it |
|---|---|
| **Status** | One of the values above |
| **Features** | The `F` items it delivers |
| **Decisions** | The decisions and ADRs it must respect |
| **Depends on** | Direct prerequisites only (`W`, `CT`, `RS`, `PD`) |
| **Objective** | One or two sentences: what it is for |
| **Scope** | What it builds |
| **Not in scope** | What is left out, and which item covers it (where it matters) |
| **Acceptance criteria** | Check boxes. Each one can be checked by running something: a named test, a command, a query, or a written record for steps only a person can do |
| **Tests** | Which kinds of test prove it: unit, feature (HTTP), isolation, browser, contract, manual |

---

## 2. Rules that apply to every work item

These come from decisions and are not repeated on each item.

1. **Company isolation first.** Every company table is born behind the fail-closed company guard and PostgreSQL row-level security (D-052, D-104, D-121, ADR 0003, ADR 0008). Another company's record IDs answer 404 (F1.10).
2. **The isolation suite runs on every change** and a failure blocks the release (F1.14). Every new route is added to the route sweep in the same change.
3. **No hints.** Lists, counts, snippets, panels, previews, the log and empty states reflect only what the viewer may open (D-056).
4. **Folders alone grant access.** There are no per-Document permissions (D-053, ADR 0006).
5. **Write-once where the plan says so.** Versions, Original files, log rows and Fact rows are protected by database triggers and restricted database users, not by code alone (D-061, D-101, ADR 0004).
6. **Log before you serve.** A download or preview is refused if its log entry can't be written (F5.5).
7. **Fail closed in the file pipeline.** Nothing is visible before a clean virus verdict (D-047).
8. **Privacy.** Client documents serve only that client: no AI training, no analytics on content, no search terms stored (D-033, D-067). AI features are opt-in per company and use a paid Claude API key (D-131).
9. **Claims policy.** Never say "court-admissible", "tamper-proof", "BIR-compliant", "certified true copy" or "go paperless" (D-029).
10. **Never list.** No scanner supply, no advice to destroy paper, no "Certified True Copy" feature, no SMS codes, no AGPL tools, no VirusTotal, no check-out locking, no automatic purge, no cloud OCR without opt-in (FEATURES.md "Never").
11. **Accessibility and browsers.** WCAG 2.2 AA, keyboard use, phone-friendly layouts; current Chrome, Edge, Firefox and Safari.
12. **Human review** of guard, search, log, pipeline and access code before merge (RK-77).
13. **Framework pinned.** Laravel for Rust is pinned (`=0.3.0`); upgrades are deliberate, one release at a time, with the full test suite (F0.8).
14. **Checks before every push.** `scripts/check.sh` passes before anything is pushed to `main`, and CI runs the same checks on every push. When CI on `main` is red, the next commit is the fix (Q1).
15. **A bug fix starts with a failing test.** The test fails before the fix, passes after, and stays (Q2).
16. **Nothing skips silently.** A test that can't run fails, unless a written reason says otherwise (Q2).
17. **The database enforces the rules that matter**, and tests prove it in PostgreSQL, not only in Rust (Q5).

---

## 3. Stages and gates at a glance

| Stage | Theme | Work items | Ends with | Status |
|---|---|---|---|---|
| 0 | Framework spike and skeleton | W0.1–W0.8 | **Gate 0:** spike passed or fallback chosen | **Gate 0 passed** (D-133); W0.3 partly done; W0.8 done except staging (CT-08) |
| 1 | Accounts, companies, login, isolation | W1.1–W1.12 | Two companies fully isolated, with tests | Done: W1.1–W1.12 |
| 2 | Documents, Versions, types, Folders, permissions (+ log writer) | W2.1–W2.13 | Documents can be created, versioned and protected | Done: W2.1–W2.13 |
| 3 | Capture, file pipeline, virus scanning, previews | W3.1–W3.10 | Upload → scan → Inbox → filed → preview | In progress: open since 2026-12-23, on free tools (D-187). What needs real AWS storage, a separate server or staging waits |
| 4 | OCR and search | W4.1–W4.8 | Search inside every scan, only what you may see | In progress (W4.1 to W4.7 are done, on free tools; W4.8 waits for the benchmark pages) |
| 5 | Activity log and integrity | W5.1–W5.6 | Tamper-evident log and fixity checks | In progress (W5.1, W5.3, W5.4 and W5.5 are done, and W5.2 but for real storage) |
| 6 | Contacts, Projects and Links | W6.1–W6.4 | Documents connected to clients and projects | Done 2026-12-27 (W6.1 to W6.4) |
| 7 | Admin, export, backup, operations | W7.1–W7.8 | **Gate A:** own-company pilot | In progress (W7.1 is done, before Stage 3, by the owner's choice, and W7.2 and W7.4, and W7.5, W7.6 and W7.7 in part) |
| 8 | First-client readiness | W8.1–W8.8 | **Gate B:** first external client | Pending; W8.8 is in progress, before its stage |
| 9 | Support access and conveniences | W9.1–W9.8 | **Second-client gate** | In progress (W9.1 to W9.7 are done, before their stage) |
| 10 | Workflow | W10.1–W10.7 | Approvals, reminders, requests, scan-to-email | In progress, before its stage (all are built; W10.4 waits for the AWS account and a copier) |
| 11 | Records management and evidence | W11.1–W11.7 | Retention, legal hold, disposal, evidence pack | In progress (W11.1, W11.2, W11.4, W11.5 and W11.7 are built, before their stage; the lawyer still has to read W11.5, and W11.7 waits for AWS) |
| 12 | Sharing and client portal | W12.1–W12.3 | Share links and external users | Done 2026-12-30, before its stage (W12.1 to W12.3) |
| 13 | Industry packs | W13.1–W13.16 | One pack per paper-heavy segment | In progress, before its stage (W13.1 is done; all fifteen packs are written and wait for the advisers and a trial) |
| 14 | Intelligence, Recordant Memory, signing | W14.1–W14.22 | AI extraction, auto-filing, Recordant Memory, e-signatures | In progress, before its stage (W14.5, W14.8, W14.10, W14.12 and W14.15 to W14.21 are done; W14.1, W14.2, W14.7, W14.13 and W14.14 in part) |
| 15 | Platform and growth | W15.1–W15.11 | API, integrations, mobile, sign-up, billing, SSO | In progress, before its stage (W15.1, W15.2 and W15.4 are done; W15.5 is built and waits for real phones; W15.8 is built and waits for the owner's clients at Google and Microsoft; W15.9 is built and waits for a native speaker) |
| 16 | Scale and enterprise | W16.1–W16.9 | Bigger search, own keys, government hosting | Pending |

**Total: 160 work items** covering all 222 features in [FEATURES.md](FEATURES.md), plus 8 quality and verification items that run across every stage, 15 company and legal tasks, 9 research tasks and 6 owner decisions (§13, §10, §5).

A stage may start before the previous one ends; **a gate never moves**: nothing ships to that audience until its gate is met.

---

## 4. Dependency map

### Stages and gates

Solid arrows: the later stage needs the earlier one. Dotted arrows: a company, legal, research task or owner decision that must be done first.

```mermaid
flowchart TD
    S0["Stage 0<br/>Spike and skeleton"] --> G0{{"Gate 0<br/>passed: Laravel for Rust (D-133)"}}
    G0 --> S1["Stage 1<br/>Accounts, companies, isolation"]
    S1 --> S2["Stage 2<br/>Documents, Folders, log writer"]
    S2 --> S3["Stage 3<br/>Capture and pipeline"]
    S3 --> S4["Stage 4<br/>OCR and search"]
    S2 --> S5["Stage 5<br/>Activity log and integrity"]
    S2 --> S6["Stage 6<br/>Contacts, Projects, Links"]
    S4 --> S7["Stage 7<br/>Admin, export, backup, ops"]
    S5 --> S7
    S6 --> S7
    S7 --> GA{{"Gate A<br/>own-company pilot"}}
    GA --> S8["Stage 8<br/>First-client readiness"]
    S8 --> GB{{"Gate B<br/>first external client"}}
    GB --> S9["Stage 9<br/>Support access, conveniences"]
    S9 --> G2{{"Second-client gate"}}
    G2 --> S10["Stage 10<br/>Workflow"]
    G2 --> S11["Stage 11<br/>Records management"]
    S10 --> S12["Stage 12<br/>Sharing and portal"]
    S11 --> S12
    S10 --> S13["Stage 13<br/>Industry packs"]
    S11 --> S13
    S13 --> S14["Stage 14<br/>Intelligence, Recordant Memory, signing"]
    S12 --> S15["Stage 15<br/>Platform and growth"]
    S14 --> S15
    S15 --> S16["Stage 16<br/>Scale and enterprise"]

    H["CT-08 hosting chosen"] -.-> GA
    OC["CT-09 on-call named"] -.-> GA
    L["CT-01 NPC/DPO, CT-06 addendum, CT-07 claims review"] -.-> GB
    BR["CT-11 trademark and domain"] -.-> GB
    FC["CT-12 first client chosen"] -.-> GB
    BM["CT-10 benchmark pages"] -.-> GB
    T["CT-03/CT-04 lawyer and tax answers"] -.-> S11
    R1["RS-01..RS-06 pack research"] -.-> S13
    R7["RS-07 embedding benchmark"] -.-> S14
    PR["Pricing reopened (D-126)"] -.-> S15
```

### Critical path to the own-company pilot (Gate A)

```mermaid
flowchart LR
    W07["W0.7 go: Laravel for Rust (done)"] --> W08["W0.8 production skeleton and CI (done, staging waits)"]
    W08 --> W12["W1.2 company guard and RLS"]
    W12 --> W21["W2.1 core model"]
    W21 --> W24["W2.4 log writer"]
    W21 --> W27["W2.7 Folders and access"]
    W24 --> W31["W3.1 storage layout"]
    W27 --> W31
    W31 --> W33["W3.3 fail-closed pipeline"]
    W33 --> W37["W3.7 Inbox and filing"]
    W37 --> W41["W4.1 OCR pipeline"]
    W41 --> W44["W4.4 search port"]
    W44 --> W75["W7.5 backups and restore"]
    W75 --> W78["W7.8 Gate A review"]
```

The longest chain runs through the company guard, the core model, the log writer, the file pipeline, OCR and search. Contacts and Projects (Stage 6) and the log's integrity features (Stage 5) can run alongside Stages 3–4.

---

## 5. Decisions waiting for the owner

| ID | Decision | Blocks | Recommendation |
|---|---|---|---|
| **PD-01** | Go on with Laravel for Rust, or fall back to Laravel (PHP) with the same React pages (F0.9, D-122) | W0.7, then every stage | **Decided 2026-12-10: go on with Laravel for Rust (D-133).** The spike passed all six D-122 criteria on one machine; W0.3 is still repeated on separate servers (W3.5) |
| **PD-02** | The three-step reading plan | W4.1, W4.2, W14.6 | **Decided 2026-12-22: approved (D-185).** |
| **PD-03** | Who may use "what did our records say on a date" (F14.21, OQ-042) | W14.17 | Company admins and users with the `export` ability, because it shows later-corrected facts. **Taken as recommended (D-222)** |
| **PD-04** | SVG files, and Visio and draw.io diagrams | W3.4 | **Decided 2026-12-22: accepted (D-186).** |
| **PD-05** | Does anyone besides the owner sign off the gates (OQ-036) | All gate reviews | The owner signs until told otherwise |
| **PD-06** | The model behind AI features and the per-company cost cap (D-131) | W14.1 | Start with the current Claude Opus model; measure cost per page in W14.1 before choosing a cheaper model |

---
## 6. Work-item index

One row per work item. "Depends on" lists direct prerequisites only. The full item is in §7 or §8.

### Stage 0 — Framework spike and skeleton

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W0.1](#w01--app-skeleton) | App skeleton | F0.1 | — | Done (spike) |
| [W0.2](#w02--resumable-upload-spike) | Resumable upload spike | F0.2 | W0.1 | Done (spike) |
| [W0.3](#w03--separate-worker-spike) | Separate worker spike | F0.3 | W0.2 | Partly done |
| [W0.4](#w04--inertia-pages-spike) | Inertia pages spike | F0.4 | W0.1 | Done (spike) |
| [W0.5](#w05--login-and-mfa-spike) | Login and MFA spike | F0.5 | W0.1 | Done (spike) |
| [W0.6](#w06--database-protections-and-isolation-test-spike) | Database protections and isolation test spike | F0.6, F0.7 | W0.1 | Done (spike) |
| [W0.7](#w07--spike-report-version-pin-and-go-or-fall-back) | Spike report, version pin, go or fall back | F0.8, F0.9 | W0.2–W0.6, PD-01 | Done |
| [W0.8](#w08--production-skeleton-and-continuous-integration) | Production skeleton and continuous integration | F0.1, F0.8 | W0.7 | Done except staging (CT-08) |

### Stage 1 — Accounts, companies, login and isolation

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W1.1](#w11--companies-and-our-staff-console) | Companies and our staff console | F1.1, F1.13 | W1.2 | Done |
| [W1.2](#w12--fail-closed-company-guard-and-row-level-security) | Fail-closed company guard and row-level security | F1.8, F1.9, F1.10 | W0.8 | Done |
| [W1.3](#w13--login-verification-reset-and-lockout) | Login, verification, reset and lockout | F1.4 | W1.2 | Done |
| [W1.4](#w14--invitations) | Invitations | F1.2 | W1.1, W1.3 | Done |
| [W1.5](#w15--several-companies-per-user-and-the-company-switcher) | Several companies per user and the company switcher | F1.3 | W1.4, W1.6 | Done |
| [W1.6](#w16--mfa-authenticator-app-passkeys-recovery) | MFA: authenticator app, passkeys, recovery | F1.5 | W1.3 | Done |
| [W1.7](#w17--sessions) | Sessions | F1.6 | W1.3 | Done |
| [W1.8](#w18--roles-and-abilities) | Roles and abilities | F1.7 | W1.2 | Done |
| [W1.9](#w19--password-re-entry) | Password re-entry | F1.11 | W1.3 | Done |
| [W1.10](#w110--security-log) | Security log | F1.12 | W1.3, W2.4 | Done |
| [W1.11](#w111--isolation-test-suite-and-route-sweep) | Isolation test suite and route sweep | F1.14 | W1.2 | Done |
| [W1.12](#w112--time-handling) | Time handling | F1.15 | W0.8 | Done |

### Stage 2 — Documents, Versions, types, Folders and permissions

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W2.1](#w21--core-document-model) | Core Document model | F2.1 | W1.2 | Done |
| [W2.2](#w22--version-states-official-marking-and-drafts) | Version states, Official marking and Drafts | F2.2, F2.3, F2.4 | W2.1, W2.4, W2.7 | Done |
| [W2.3](#w23--document-types-presets-and-custom-types) | Document types: presets and custom types | F2.5, F2.6 | W2.1 | Done |
| [W2.4](#w24--log-writer-and-no-log-no-access) | Log writer and "no log, no access" | F5.1–F5.6 | W2.1 | Done |
| [W2.5](#w25--details-and-details-history) | Details and details history | F2.7, F2.8 | W2.3, W2.4 | Done |
| [W2.6](#w26--paper-original-revision-label-expiry-and-sensitivity) | Paper original, revision label, expiry and sensitivity | F2.9–F2.12 | W2.5 | Done |
| [W2.7](#w27--folders-and-access-levels) | Folders and access levels | F2.15, F2.16 | W2.1, W1.8 | Done |
| [W2.8](#w28--confidential-folders) | Confidential folders | F2.17 | W2.7, W2.4 | Done |
| [W2.9](#w29--why-can-i-see-this-who-can-see-this-and-no-hints) | "Why can I see this?", "Who can see this?" and no hints | F2.18, F2.19 | W2.7, W2.8 | Done |
| [W2.10](#w210--trash-and-permanent-delete) | Trash and permanent delete | F2.13 | W2.2, W1.9 | Done |
| [W2.11](#w211--signed-pdfs-left-untouched) | Signed PDFs left untouched | F2.14 | W2.1 | Done |
| [W2.12](#w212--saved-filters) | Saved filters | F2.20 | W2.5 | Done |
| [W2.13](#w213--document-page-and-folder-list-screens) | Document page and Folder list screens | F2.21 | W2.2, W2.5, W2.9 | Done |

### Stage 3 — Capture, file pipeline, virus scanning, previews

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W3.1](#w31--storage-layout-and-original-file-versioning) | Storage layout and Original-file versioning | F3.16, F3.17 | W2.1 | Partly done |
| [W3.2](#w32--browser-and-phone-upload) | Browser and phone upload | F3.1, F3.2 | W3.1, W0.2 | Done |
| [W3.3](#w33--fail-closed-pipeline-and-failure-handling) | Fail-closed pipeline and failure handling | F3.3, F3.4, F3.5 | W3.2, W3.5 | Done |
| [W3.4](#w34--file-tools-in-isolation-and-file-formats) | File tools in isolation and file formats | F3.6, F3.8 | W3.5 | Done |
| [W3.5](#w35--processing-server) | Processing server | F3.7 | W0.3 | Partly done |
| [W3.6](#w36--previews-and-downloads) | Previews and downloads | F3.9, F3.10 | W3.4, W2.4 | Partly done |
| [W3.7](#w37--inbox-filing-and-capture-record) | Inbox, filing and capture record | F3.11, F3.12, F3.13, F3.15 | W3.3, W2.2, W2.7 | Done |
| [W3.8](#w38--duplicates) | Duplicates | F3.14 | W3.3 | Done |
| [W3.9](#w39--scanner-guide) | Scanner guide | F3.18 | W3.2 | Partly done |
| [W3.10](#w310--stage-3-end-to-end-check) | Stage 3 end-to-end check | All of Stage 3 | W3.1–W3.9 | Partly done |

### Stage 4 — OCR and search

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W4.1](#w41--ocr-pipeline) | OCR pipeline | F4.1, F4.2, F4.4, F4.5, F4.11 | W3.4 | Done |
| [W4.2](#w42--page-clean-up-and-page-confidence) | Page clean-up and page confidence | F4.3, F4.8 | W4.1 | Done |
| [W4.3](#w43--ocr-queue-cap-re-run-and-page-meter) | OCR queue, cap, re-run and page meter | F4.6, F4.7, F4.9, F4.10 | W4.1 | Done |
| [W4.4](#w44--search-port-and-postgresql-adapter) | Search port and PostgreSQL adapter | F4.13, F4.14 | W4.1, W2.7 | Done |
| [W4.5](#w45--identifiers-and-type-aliases) | Identifiers and type aliases | F4.15, F4.16 | W4.4 | Done |
| [W4.6](#w46--snippets-filters-and-sorting) | Snippets, filters and sorting | F4.17, F4.18 | W4.4 | Done |
| [W4.7](#w47--search-privacy-and-measurements) | Search privacy and measurements | F4.19, F4.20 | W4.4 | Done |
| [W4.8](#w48--ocr-benchmark-and-search-and-leak-test) | OCR benchmark and search-and-leak test | F4.12, F4.21 | W4.3, W4.6, CT-10 | In progress (waits for the pages, CT-10) |

### Stage 5 — Activity log and integrity

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W5.1](#w51--hash-chain) | Hash chain | F5.7 | W2.4 | Done |
| [W5.2](#w52--log-digest-and-nightly-verification) | Log digest and nightly verification | F5.8 | W5.1, W3.1 | Partly done |
| [W5.3](#w53--fixity-checks) | Fixity checks | F5.9 | W3.3 | Done |
| [W5.4](#w54--activity-page) | Activity page | F5.10 | W2.4, W2.9 | Done |
| [W5.5](#w55--security-log-copy-and-retention) | Security log copy and retention | F5.11, F5.12 | W1.10 | Done |
| [W5.6](#w56--tamper-evident-claim-gate) | "Tamper-evident" claim gate | F5.13 | W5.1, W5.2 | Pending |

### Stage 6 — Contacts, Projects and Links

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W6.1](#w61--contacts) | Contacts | F6.1 | W1.2 | Done |
| [W6.2](#w62--projects) | Projects | F6.2 | W6.1 | Done |
| [W6.3](#w63--labelled-links) | Labelled Links | F6.3, F6.5, F6.6 | W6.2, W3.7 | Done |
| [W6.4](#w64--contact-and-project-pages) | Contact and Project pages | F6.4, F6.7, F6.8 | W6.3, W2.9 | Done |

### Stage 7 — Admin, export, backup and operations → Gate A

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W7.1](#w71--company-settings-and-user-admin) | Company settings and user admin | F7.1, F7.2 | W1.8 | Done |
| [W7.2](#w72--usage-page) | Usage page | F7.3 | W4.3, W3.1 | Done |
| [W7.3](#w73--company-export-and-exit) | Company export and exit | F7.4, F7.5 | W6.3, W5.4 | Done |
| [W7.4](#w74--purge-ledger-restore-marker-and-delete-categories) | Purge ledger, restore marker and delete categories | F7.6, F7.7 | W2.10, W3.1 | Done |
| [W7.5](#w75--backups-and-restore-checks) | Backups and restore checks | F7.8, F7.9 | W7.4, W7.7 | Partly done; waits for the AWS accounts (D-255) |
| [W7.6](#w76--alerts-and-on-call) | Alerts and on-call | F7.10, F7.11 | W3.3, W5.2, CT-09 | Partly done |
| [W7.7](#w77--infrastructure-as-code-and-hosting) | Infrastructure as code and hosting | F7.12, F7.13 | CT-08 | Partly done |
| [W7.8](#w78--gate-a-review) | Gate A review | F7.14 | W7.1–W7.7, all of Stages 1–6 | Pending |

### Stage 8 — First-client readiness → Gate B

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W8.1](#w81--integrity-checks-in-production) | Integrity checks in production | F8.1 | W5.1–W5.3, W7.8 | Pending |
| [W8.2](#w82--locked-backups-and-the-first-restore-drill) | Locked backups and the first restore drill | F8.2 | W7.5 | Pending |
| [W8.3](#w83--mfa-enforced-for-admins) | MFA enforced for admins | F8.3 | W1.6 | Partly done |
| [W8.4](#w84--interim-support-policy) | Interim support policy | F8.4 | W7.8 | Pending |
| [W8.5](#w85--exit-runbook-tested) | Exit runbook tested | F8.5 | W7.3, W7.4 | Pending |
| [W8.6](#w86--benchmark-search-test-and-pilot-report) | Benchmark, search test and pilot report | F8.6, F8.7 | W4.8, W7.8 | Pending |
| [W8.7](#w87--gate-b-review-and-company-privacy-tasks) | Gate B review and company privacy tasks | F8.8 | W8.1–W8.6, W8.8, CT-01, CT-06, CT-07, CT-11, CT-12 | Pending |
| [W8.8](#w88--guide-for-the-people-who-use-recordant) | Guide for the people who use Recordant | F8.9 | W2.13, W3.7 | In progress, before its stage (D-260) |

### Stage 9 — Support access and conveniences → Second-client gate

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W9.1](#w91--support-access-workflow) | Support access workflow | F9.1 | W8.7 | Done, before its stage; off until the contract allows it |
| [W9.2](#w92--stale-draft-warning-and-related-documents) | Stale-draft warning and related documents | F9.2, F9.3 | W2.2 | Done |
| [W9.3](#w93--include-history-and-search-trash) | Include history and Search Trash | F9.4 | W4.4, W2.10 | Done |
| [W9.4](#w94--taglish-synonyms-and-the-ocr-quality-flag) | Taglish synonyms and the OCR-quality flag | F9.5, F9.6 | W4.4, W4.2 | Done |
| [W9.5](#w95--searchable-pdfa-copy) | Searchable PDF/A copy | F9.7 | W4.1 | Done |
| [W9.6](#w96--self-service-export) | Self-service export | F9.8 | W7.3 | Done |
| [W9.7](#w97--range-filters) | Range filters | F9.9 (dropped, D-184), F9.10 | W6.3, W2.5 | Done |
| [W9.8](#w98--quarterly-drill-and-second-client-gate-review) | Quarterly drill and second-client gate review | F9.11 | W9.1, W8.2 | Pending |

### Stage 10 — Workflow

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W10.1](#w101--approval-chains) | Approval chains | F10.1 | W2.2, W9.8 | Done, before its stage |
| [W10.2](#w102--reminders) | Reminders | F10.2 | W2.6, W10.5 | Done, before its stage (D-229) |
| [W10.3](#w103--document-requests-and-the-missing-documents-checklist) | Document requests and the missing-documents checklist | F10.3, F10.4 | W6.4, W10.5 | Done, before its stage (D-231) |
| [W10.4](#w104--scan-to-email) | Scan-to-email | F10.5 | W3.3, CT-13 | Partly done; waits for the AWS account and a copier (D-256) |
| [W10.5](#w105--notifications) | Notifications | F10.6 | W9.8 | Done, before its stage (D-228) |
| [W10.6](#w106--comments-and-mentions) | Comments and mentions | F10.7 | W10.5 | Done, before its stage (D-230) |
| [W10.7](#w107--reports) | Reports | F10.8 | W10.3 | Done, before its stage |

### Stage 11 — Records management and evidence

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W11.1](#w111--retention-rules-and-schedules) | Retention rules and schedules | F11.1, F11.8 | W9.8, CT-03, CT-04 | In progress: built, before its stage; periods of our own wait for the advisers |
| [W11.2](#w112--legal-hold) | Legal hold | F11.2 | W11.1 | Done, before its stage |
| [W11.3](#w113--disposal-log-and-certified-deletion) | Disposal log and certified deletion | F11.3 | W11.1, W7.4 | Done (2026-12-29), before its stage (D-237) |
| [W11.4](#w114--data-subject-tools) | Data-subject tools | F11.4 | W4.4, W5.1 | Done (2026-12-27) |
| [W11.5](#w115--evidence-pack) | Evidence pack | F11.5 | W5.3, W5.4 | In progress (waits for the lawyer, CT-04) |
| [W11.6](#w116--time-stamps-on-the-log-digest) | Time-stamps on the Log digest | F11.6 | W5.2, RS-09 | Done, before its stage |
| [W11.7](#w117--database-audit-logging) | Database audit logging | F11.7 | W7.7 | Partly done 2026-12-28 (D-223); waits for AWS |

### Stage 12 — Sharing and client portal

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W12.1](#w121--share-links) | Share links | F12.1 | W3.6, W5.4 | Done, before its stage (D-248) |
| [W12.2](#w122--client-portal-and-requests-through-it) | Client portal and requests through it | F12.2, F12.3 | W12.1, W10.3 | Done, before its stage (D-250) |
| [W12.3](#w123--guest-upload-links) | Guest upload links | F12.4 | W12.2 | Done, before its stage (D-254) |

### Stage 13 — Industry packs

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W13.1](#w131--pack-framework-and-pack-builder) | Pack framework and pack builder | F13.16 | W2.3, W10.2, W11.1 | Done (2026-12-29), before its stage (D-238) |
| [W13.2](#w132w1316--the-fifteen-industry-packs) | Accounting, bookkeeping and audit pack | F13.1 | W13.1, CT-03, CT-04 | In progress: written (D-243); waits for the advisers and a trial |
| [W13.3](#w132w1316--the-fifteen-industry-packs) | Law firm pack | F13.2 | W13.1, RS-03 | In progress: written (D-243); waits for the lawyer and a trial |
| [W13.4](#w132w1316--the-fifteen-industry-packs) | Construction, engineering and architecture pack | F13.3 | W13.1, RS-04 | In progress: written (D-243); waits for RS-04, the lawyer and a trial |
| [W13.5](#w132w1316--the-fifteen-industry-packs) | Government offices and LGUs pack | F13.4 | W13.1, RS-01 | In progress: written (D-245); waits for the lawyer and a trial |
| [W13.6](#w132w1316--the-fifteen-industry-packs) | Clinics, hospitals and laboratories pack | F13.5 | W13.1, RS-02 | In progress: written (D-245); waits for the lawyer and a trial |
| [W13.7](#w132w1316--the-fifteen-industry-packs) | Schools and universities pack | F13.6 | W13.1, RS-06 | In progress: written (D-245); waits for the lawyer and a trial |
| [W13.8](#w132w1316--the-fifteen-industry-packs) | Real estate and property management pack | F13.7 | W13.1, CT-04 | In progress: written (D-244); waits for the lawyer and a trial |
| [W13.9](#w132w1316--the-fifteen-industry-packs) | Banks, lending, cooperatives and microfinance pack | F13.8 | W13.1, RS-05 | In progress: written (D-245); waits for the lawyer and a trial |
| [W13.10](#w132w1316--the-fifteen-industry-packs) | Insurance agencies and brokers pack | F13.9 | W13.1, RS-06 | In progress: written (D-245); waits for the lawyer and a trial |
| [W13.11](#w132w1316--the-fifteen-industry-packs) | HR, manpower and BPO pack | F13.10 | W13.1, CT-04 | In progress: written (D-244); waits for the lawyer and a trial |
| [W13.12](#w132w1316--the-fifteen-industry-packs) | Logistics, freight and customs brokers pack | F13.11 | W13.1, RS-06 | In progress: written (D-245); waits for the lawyer and a trial |
| [W13.13](#w132w1316--the-fifteen-industry-packs) | Manufacturing, distribution and quality (ISO) pack | F13.12 | W13.1, W10.1 | In progress: written (D-242); not yet shown to such a company, nor published |
| [W13.14](#w132w1316--the-fifteen-industry-packs) | Pharmacies and drug distributors pack | F13.13 | W13.1, RS-06 | In progress: written (D-245); waits for the lawyer and a trial |
| [W13.15](#w132w1316--the-fifteen-industry-packs) | NGOs, foundations, associations, HOAs and condominiums pack | F13.14 | W13.1 | In progress: written (D-242); waits for the advisers and a trial |
| [W13.16](#w132w1316--the-fifteen-industry-packs) | Travel and immigration agencies pack | F13.15 | W13.1, RS-06 | In progress: written (D-245); waits for the lawyer and a trial |

### Stage 14 — Intelligence, Recordant Memory and signing

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W14.1](#w141--ai-foundation-claude-api-opt-in-metering-and-cost-cap) | AI foundation: Claude API, opt-in, metering and cost cap | D-131 | W7.1, CT-15, PD-06 | Partly done; waits for the account and the lawyer (D-259) |
| [W14.2](#w142--ai-field-extraction) | AI field extraction | F14.1 | W14.1, W2.5 | Pending |
| [W14.3](#w143--auto-suggest-filing) | Auto-suggest filing | F14.2 | W14.1, W6.3 | Pending |
| [W14.4](#w144--auto-split-scans) | Auto-split scans | F14.3 | W3.7 | Done (2026-12-30) |
| [W14.5](#w145--barcodes-qr-codes-and-table-extraction) | Barcodes, QR codes and table extraction | F14.4, F14.5 | W4.1 | Done (2026-12-27) |
| [W14.6](#w146--more-reading-engines) | More reading engines | F14.6 | W4.8 | Pending |
| [W14.7](#w147--unlock-encrypted-files) | Unlock encrypted files | F14.7 | W3.3 | Done |
| [W14.8](#w148--per-user-search-suggestions) | Per-user search suggestions | F14.8 | W4.4 | Done (2026-12-27) |
| [W14.9](#w149--e-signatures-and-signature-status) | E-signatures and signature status | F14.9, F14.13 | W2.11, RS-08 | Status done (D-227); signing waits for the lawyer |
| [W14.10](#w1410--document-templates) | Document templates | F14.10 | W6.2 | Done (2026-12-27) |
| [W14.11](#w1411--copy-issued-from-company-records) | "Copy issued from [Company] records" | F14.11 | CT-04 | Pending |
| [W14.12](#w1412--memory-schema-facts-with-two-dates-sources-and-typed-values) | Memory schema: Facts, two dates, sources, typed values | F14.14, F14.15, F14.24 | W2.2, W5.1 | Done (2026-12-28), before its stage (D-222) |
| [W14.13](#w1413--fact-templates-and-subjects) | Fact templates and subjects | F14.16, F14.27 | W14.12, W13.1 | Partly done (D-224, D-225, D-239): the lists, also from packs, and merging |
| [W14.14](#w1414--fact-extraction) | Fact extraction | F14.17 | W14.1, W14.13 | Partly done; accuracy waits for the account (D-263) |
| [W14.15](#w1415--fact-proposals-and-approval) | Fact proposals and approval | F14.18 | W14.14 | Done (2026-12-30), before its stage (D-263) |
| [W14.16](#w1416--one-value-at-a-time-and-amendments) | One value at a time, and amendments | F14.19 | W14.15, W9.2 | Done (2026-12-30), before its stage (D-222, D-263) |
| [W14.17](#w1417--fact-timeline-and-what-did-our-records-say-on) | Fact timeline and "What did our records say on…" | F14.20, F14.21 | W14.16, W14.19, PD-03 | Done (2026-12-28), before its stage (D-222) |
| [W14.18](#w1418--search-facts-by-words-and-meaning) | Search Facts by words and meaning | F14.22 | W14.19, RS-07 | Done, before its stage (D-246); needs a larger web server on AWS |
| [W14.19](#w1419--facts-follow-folder-access) | Facts follow Folder access | F14.23 | W14.12 | Done (2026-12-28), before its stage (D-222) |
| [W14.20](#w1420--self-correction-when-versions-change) | Self-correction when Versions change | F14.25 | W14.15 | Done (2026-12-28), before its stage (D-222) |
| [W14.21](#w1421--facts-leave-with-their-documents) | Facts leave with their Documents | F14.26 | W14.12, W11.3, W11.4 | Done (2026-12-28), before its stage (D-222) |
| [W14.22](#w1422--ask-your-documents) | Ask your documents | F14.12 | W14.18, W4.4 | Pending |

### Stage 15 — Platform and growth

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W15.1](#w151--public-api) | Public API | F15.1 | W9.8 | Done (2026-12-29), before its stage (D-240) |
| [W15.2](#w152--webhooks) | Webhooks | F15.2 | W15.1 | Done (2026-12-29), before its stage (D-241) |
| [W15.3](#w153--integrations) | Integrations | F15.3 | W15.1, W15.2 | Pending |
| [W15.4](#w154--bulk-import) | Bulk import | F15.4 | W3.3, W4.3 | Done (2026-12-28), before its stage (D-220) |
| [W15.5](#w155--mobile-app) | Mobile app | F15.5 | W15.1 | Partly done (D-252): waits for real phones, and for the owner about notifications |
| [W15.6](#w156--self-sign-up-and-trial) | Self-sign-up and trial | F15.6 | W15.7, CT-11 | Pending |
| [W15.7](#w157--plans-quotas-and-billing) | Plans, quotas and billing | F15.7 | W7.2, pricing decision (D-126) | Blocked (pricing) |
| [W15.8](#w158--single-sign-on) | Single sign-on | F15.8 | W1.6 | In progress, before its stage (D-221) |
| [W15.9](#w159--filipino-interface) | Filipino interface | F15.9 | W2.13 | Partly done (D-253): built and off until a native speaker has read it; the Activity log and emails are still in English |
| [W15.10](#w1510--partner-and-reseller-accounts) | Partner and reseller accounts | F15.10 | W1.5, W15.7 | Pending |
| [W15.11](#w1511--watch-folder-agent-or-browser-scanning) | Watch-folder agent or browser scanning | F15.11 | A paying client insists (D-015) | Pending |

### Stage 16 — Scale and enterprise

| ID | Work item | Features | Depends on | Status |
|---|---|---|---|---|
| [W16.1](#stage-16--scale-and-enterprise-1) | Search engine behind the search port | F16.1 | W4.7 trigger held two weeks | Pending |
| [W16.2](#stage-16--scale-and-enterprise-1) | Separate OCR server and autoscaling workers | F16.2 | W4.3 backlog trigger | Pending |
| [W16.3](#stage-16--scale-and-enterprise-1) | Per-company encryption keys | F16.3 | A contract requires it | Pending |
| [W16.4](#stage-16--scale-and-enterprise-1) | Philippine or government hosting | F16.4 | RS-01, a client requires it | Pending |
| [W16.5](#stage-16--scale-and-enterprise-1) | Load test | F16.5 | About 1 million Documents in sight | Pending |
| [W16.6](#stage-16--scale-and-enterprise-1) | Yearly penetration test and full rebuild drill | F16.6 | W7.7 | Pending |
| [W16.7](#stage-16--scale-and-enterprise-1) | ISO 27001 evidence | F16.7 | W5.5, W7.5 | Pending |
| [W16.8](#stage-16--scale-and-enterprise-1) | Security hardening | F16.8 | W3.4 | Partly done (D-257): stored files are shown to the virus scanner again |
| [W16.9](#stage-16--scale-and-enterprise-1) | Recovery extras | F16.9 | W7.5 | Pending |

### Feature coverage check

Every feature in [FEATURES.md](FEATURES.md) is delivered by exactly one work item, except F0.1 and F0.8, which are proven in the spike (W0.1, W0.7) and repeated for production (W0.8). The log writer features F5.1–F5.6 are built in Stage 2 (W2.4), before downloads and previews ship, as FEATURES.md requires (D-104).

| Stage | Features | Work items |
|---|---|---|
| 0 | F0.1–F0.9 (9) | W0.1–W0.8 |
| 1 | F1.1–F1.15 (15) | W1.1–W1.12 |
| 2 | F2.1–F2.21 (21) | W2.1–W2.13 (W2.4 also covers F5.1–F5.6) |
| 3 | F3.1–F3.18 (18) | W3.1–W3.10 |
| 4 | F4.1–F4.21 (21) | W4.1–W4.8 |
| 5 | F5.1–F5.13 (13) | W2.4 and W5.1–W5.6 |
| 6 | F6.1–F6.8 (8) | W6.1–W6.4 |
| 7 | F7.1–F7.14 (14) | W7.1–W7.8 |
| 8 | F8.1–F8.9 (9) | W8.1–W8.8 |
| 9 | F9.1–F9.11 (11) | W9.1–W9.8 |
| 10 | F10.1–F10.8 (8) | W10.1–W10.7 |
| 11 | F11.1–F11.8 (8) | W11.1–W11.7 |
| 12 | F12.1–F12.4 (4) | W12.1–W12.3 |
| 13 | F13.1–F13.16 (16) | W13.1–W13.16 |
| 14 | F14.1–F14.27 (27) | W14.1–W14.22 |
| 15 | F15.1–F15.11 (11) | W15.1–W15.11 |
| 16 | F16.1–F16.9 (9) | W16.1–W16.9 |
| **Total** | **222 features** | **160 work items** |

---
## 7. Work items, Stages 0–8 (to the first external client)

### Stage 0 — Framework spike and skeleton

Goal: prove that Laravel for Rust can carry Recordant before anything else is built (D-122). Code: [the repository root](../../README.md) (in `app/` until D-136) (the spike code as tested is kept at commit [`95f43b1`](https://github.com/Enriquez-Johnmark/recordant/tree/95f43b14f42145c731781681a7bb2d48f1843330/spike/recordant)). Report: [SPIKE-REPORT.md](../spike/report/SPIKE-REPORT.md).

#### W0.1 — App skeleton

**Status:** Done (spike) · **Features:** F0.1 · **Decisions:** D-116, D-121, D-129 · **Depends on:** —

**Objective:** One codebase on Laravel for Rust with Inertia, React, TypeScript, Tailwind CSS, shadcn/ui and PostgreSQL, with tests and checks on every change.

**Scope**
- Rust crate `recordant` on `laravel-rust =0.3.0`; Inertia v3 with React 19 and TypeScript; Tailwind CSS 4; shadcn/ui components; Vite build.
- PostgreSQL 16 with migrations; database queue; sessions.
- `cargo test`, `tsc --noEmit` and `npm run build` as the minimum checks.

**Acceptance criteria**
- [x] `cargo test` passes (28 tests in the spike).
- [x] `npx tsc --noEmit` and `npm run build` pass.
- [x] The app starts and serves an Inertia page against PostgreSQL.

**Tests:** feature tests; build checks. **Carried into:** W0.8 makes this the production skeleton.

#### W0.2 — Resumable upload spike

**Status:** Done (spike) · **Features:** F0.2 · **Decisions:** D-046, D-122 · **Depends on:** W0.1

**Objective:** Prove that large files upload in parts straight to quarantine storage and resume after a dropped connection.

**Scope**
- Multipart upload through 15-minute signed part URLs (AWS SDK; the framework signs single uploads only).
- The server completes the upload from storage's own list of parts, not from the browser's claim.
- Resume state kept in the browser (`recordant-upload:` keys).

**Acceptance criteria**
- [x] A dropped part is re-sent alone after the file is chosen again (browser check `tests/browser/inbox-flow.cjs`).
- [x] Completion uses storage's part list (`tests/uploads.rs`).
- [ ] Repeated against the chosen S3-compatible storage with one key per bucket and role, CORS included (moved to W3.1).
- [ ] 1 GB file on a slow connection (moved to W3.2).

**Tests:** feature tests, browser check.

#### W0.3 — Separate worker spike

**Status:** Partly done · **Features:** F0.3 · **Decisions:** D-099, D-122 · **Depends on:** W0.2

**Objective:** Prove the queue worker can run with its own settings file and no web secrets.

**Scope**
- `queue:work` started from its own `.env.worker`; the web settings hold no documents-bucket keys.
- The scan job `uploads.scan` copies checked files from quarantine to documents.

**Acceptance criteria**
- [x] Worker runs as a separate process from its own settings file.
- [x] The web process has no keys for the documents bucket (tested).
- [ ] Worker runs on a **second server** with no web secrets (moved to W3.5).
- [x] Worker has its **own database login** with only the rights it needs (moved to W3.5: `the_worker_has_the_columns_its_jobs_use`).
- [ ] Storage **refuses** the web key on the documents bucket, on real storage (moved to W3.1).

**Tests:** feature test; infrastructure check on real servers.

#### W0.4 — Inertia pages spike

**Status:** Done (spike) · **Features:** F0.4 · **Decisions:** D-112, D-122 · **Depends on:** W0.1

**Objective:** Prove Inertia React pages work for the hardest early screen: the Inbox list with the filing panel beside it.

**Acceptance criteria**
- [x] Inbox shows uploading, security check, ready and rejected states, with live refresh during the check.
- [x] After filing, the next ready item is selected (D-112) (`tests/inbox.rs`, screenshots in the report).

**Tests:** feature tests, browser check.

#### W0.5 — Login and MFA spike

**Status:** Done (spike) · **Features:** F0.5 · **Decisions:** D-058, D-122 · **Depends on:** W0.1

**Objective:** Prove password plus authenticator-app MFA and the 60-minute idle logout.

**Acceptance criteria**
- [x] First sign-in enrols with a QR code; each code works once; the pending step expires after 5 minutes; attempts are rate-limited; the secret is stored encrypted (`tests/auth.rs`).
- [x] The session ends after 60 idle minutes (tested with time travel).
- [ ] Recovery codes and admin reset of MFA (moved to W1.6).

**Tests:** feature tests.

#### W0.6 — Database protections and isolation test spike

**Status:** Done (spike) · **Features:** F0.6, F0.7 · **Decisions:** D-052, D-061, D-101, D-121, D-122 · **Depends on:** W0.1

**Objective:** Prove row-level security, write-once triggers and restricted database users can all be created by migrations, and that a two-company test runs in the parallel suite.

**Acceptance criteria**
- [x] Forced row-level security on every company table; write-once triggers on file versions and the log; an app role that can only read and insert log rows; a purge role that alone may delete (`database/sql/0002_tenancy.sql`).
- [x] Nine isolation tests pass in parallel, each on its own database copy (`tests/tenancy.rs`).
- [x] Each refusal checked by hand in `psql` to confirm the right guard caused it.
- [x] Production connects as a login role that **is** the app role, and roles are created by provisioning, not migrations (done in W1.2: `database/provision.sql`, `db:check-login`).

**Tests:** isolation tests.

#### W0.7 — Spike report, version pin and go or fall back

**Status:** Done · **Features:** F0.8, F0.9 · **Decisions:** D-122, D-133 · **Depends on:** W0.2–W0.6, PD-01

**Objective:** Record the result of each criterion and get the owner's decision: go on with Laravel for Rust, or fall back to Laravel (PHP) with the same React pages.

**Scope**
- Spike report written (done). Framework pinned at `=0.3.0` (done).
- Owner reads the report and decides (PD-01). The decision is recorded in the decision log.

**Acceptance criteria**
- [x] Spike report with pass or fail per criterion and the open follow-ups.
- [x] `laravel-rust` pinned exactly in `Cargo.toml`.
- [x] Owner's decision recorded in [DECISION-LOG.md](DECISION-LOG.md): go on with Laravel for Rust (D-133, 2026-12-10).
- [x] If fallback: a replan of Stage 0 for Laravel (PHP). Not needed: the fallback was not taken.

**Gate:** this closes **Gate 0**.

#### W0.8 — Production skeleton and continuous integration

**Status:** Done except staging (waits for hosting, CT-08) · **Features:** F0.1, F0.8 · **Decisions:** D-121, D-122, RK-77, RK-86 · **Depends on:** W0.7

**Objective:** Turn the spike into the production codebase with automatic checks that block a bad change.

**Scope**
- Move the app from `spike/recordant/` to `app/` (since D-136, the [repository root](../../README.md)); keep the spike folder as a record.
- Carry over the spike's CI (now [`ci.yml`](../../.github/workflows/ci.yml)), `scripts/check.sh`, `deny.toml` and `rust-toolchain.toml`, pointed at the production app (Q1, Q6).
- Add what the spike lacks: linting (oxlint, see Q7) and strict TypeScript (Q7), the ignored-test check (Q2), coverage (Q3), schema and privilege checks (Q5), CodeQL and Semgrep (Q6), and the isolation suite once it exists (W1.11).
- Licence check that refuses AGPL packages (D-051), through `cargo deny`.
- Staging environment deployed from `main`; secrets stored outside the repository.
- Written upgrade procedure for the framework: one release at a time, full suite, release notes read (RK-86).
- Code-owner rule: changes to guard, search, log, pipeline and access code need a human review (RK-77).

**Done (2026-12-10):**
- The app is in `app/` (since D-136, the [repository root](../../README.md)); the spike folder is a record. CI is renamed from `spike-ci.yml` to [`ci.yml`](../../.github/workflows/ci.yml).
- [`TESTING.md`](../../TESTING.md): how we test with Laravel for Rust's own tools, rules, critical modules. Tests grew from 28 to 49.
- New checks, each in CI and `scripts/check.sh`: ignored-test check; schema and privilege tests from the catalog; migrations as an ordinary user (managed PostgreSQL); coverage floors; oxlint and stricter TypeScript; `npm audit signatures`; Semgrep with registry and project rules; CodeQL for Rust, TypeScript and workflows (any finding fails).
- [`scripts/check-the-checks.sh`](../../scripts/check-the-checks.sh) and its [workflow](../../.github/workflows/check-the-checks.yml) plant one break for each of 11 checks and require each to fail for that reason. All 11 did, locally and on GitHub.
- [`UPGRADING.md`](../../UPGRADING.md) and [`.github/CODEOWNERS`](../../.github/CODEOWNERS).
- **Bugs found and fixed:** the sign-in company lookup returned nothing when an ordinary role owns the schema (as on managed PostgreSQL); an upload could point at another company's document; a failed upload lost its file name in the list. Two tests were weaker than their names: one passed on any error, one never reached the ownership check. Both were fixed.

**Open:** staging needs a host (CT-08). Automatic dependency update pull requests are left until pull requests are used (Q1).

**Not in scope:** production hosting (W7.7).

**Acceptance criteria**
- [x] A failing format, lint, type, test or dependency check turns CI red (shown once on purpose for each, by `check-the-checks.sh`).
- [x] `scripts/check.sh` and CI run the same steps for the production app.
- [x] A package with an AGPL licence fails the licence check (planted by `check-the-checks.sh`).
- [ ] Staging is rebuilt from `main` by one command.
- [x] The upgrade procedure is written in the repository ([`UPGRADING.md`](../../UPGRADING.md)).

**Tests:** continuous-integration run; a deliberate failing change to prove the block.

---

### Stage 1 — Accounts, companies, login and isolation

Goal: two companies fully isolated, with tests. Build order starts with the company guard (D-104). **Ends with:** two companies fully isolated; the isolation suite blocks every release.

**Order.** Done: W1.1–W1.12; Stage 1 closed with W1.10, the Security log, which took the staff console's actions and the company switches out of the app log (W1.1, W1.5).

W2.1, the core model, depends only on W1.2 and is on the critical path to Gate A, so it can start alongside the rest of Stage 1.

#### W1.1 — Companies and our staff console

**Status:** Done (the first admin invitation came with W1.4, and the Security log rows with W1.10). The company record, staff accounts (`staff:create`), suspension, the console's routes and tests, and its design (D-139: `DESIGN.md`, `tests/browser/console-flow.cjs`) · **Features:** F1.1, F1.13 · **Decisions:** D-095, D-124, D-139, D-140 · **Depends on:** W1.2

**Objective:** Each client organisation is a company, created by our staff, who can manage companies but never see their documents.

**Scope**
- Company record (name, legal name, TIN, status, settings) with a ULID. Done (migration `0009`) with the first setting, the idle time, chosen by its admins since W7.1.
- Staff console: create, suspend and reactivate companies; see usage numbers (storage, OCR pages, users). Done for storage and people; OCR pages since W7.2.
- Staff accounts are separate from company users and always need MFA. Done: a staff account is a `users` row marked staff (the framework has one sign-in guard), made only by `staff:create`; the database refuses to let it belong to a company, or a member become staff; it signs in through the same two steps, the authenticator code included.
- No route in the console returns document names, details, text or files.
- **How a company row is created under forced row-level security.** `companies` only accepts a row whose id equals the company already set, so not even the schema owner can insert a new company (found by `scripts/check-managed-postgres.sh` in W0.8). Design the path, for example a narrow security-definer function owned by an unprivileged role (as `user_company_ids()` is), and test it as an ordinary user.

**Not in scope:** public sign-up (W15.6); support access to content (W9.1).

**Acceptance criteria**
- [x] Our staff create a company and its first admin invitation. The company comes with its three preset roles (`tests/console.rs`); the invitation came with W1.4 (`staff_invite_the_first_admin_of_a_new_company`).
- [x] A suspended company's users cannot sign in; their data is untouched (`tests/suspension.rs`, `tests/companies.rs`).
- [x] A test walks every console route and finds no document content in any response (`no_console_route_shows_document_content`; the route sweep answers 404 to anyone who is not staff).
- [x] Our staff correct a company's name, registered name and TIN, with their password and a reason, and its Activity log says so (D-264; `staff_correct_a_companys_record`).
- [x] Every console action is in the Security log (W1.10): creating, suspending and reactivating a company, inviting its first admin, re-sending and cancelling that invitation, and `staff:create` (`tests/console_log.rs`).
- [x] Company creation works when the schema is owned by an ordinary role (managed PostgreSQL check). Companies are created by `console_create_company()`, owned by the `recordant_console` role, which reads no document content. Tests: `scripts/check-managed-postgres.sh`, `the_console_role_cannot_read_document_content`.

**Tests:** feature tests; the console route sweep; the managed PostgreSQL check.

#### W1.2 — Fail-closed company guard and row-level security

**Status:** Done · **Features:** F1.8, F1.9, F1.10 · **Decisions:** D-052, D-075, D-104, D-121; ADR 0003, ADR 0008 · **Depends on:** W0.8

**Objective:** No query, job or command can run without a known company, and the database refuses cross-company access even if the code is wrong.

**Scope**
- A company context set once per request, job or command; any data access without it stops with an error.
- `SET LOCAL app.company_id` inside each transaction; the policy function `app_company_id()`; forced row-level security on every company table.
- Composite keys `(company_id, id)` with ULIDs; foreign keys include `company_id`, so a row can't point at another company's row.
- Production login role **is** the app role (no switching to a stronger role); roles made by provisioning, not migrations (spike follow-up 3).
- Another company's IDs return 404, the same as IDs that don't exist.
- A migration check: a new company table without row-level security fails the build.

**Acceptance criteria**
- [x] A query with no company context raises an error and returns nothing. `app_company_id()` raises "no company is set for this transaction" (migration `2026_12_11_000001`), and the policies apply only to the app and purge roles, so the schema owner sees nothing either (`without_a_company_every_query_fails`, `the_schema_owner_sees_no_company_rows`). Two Semgrep rules fail the build on a company-table query or a transaction opened outside `tenancy::within`.
- [x] A queued job without a company stops before touching data. A job's company is a required field (`ScanUpload.company_id: Ulid`, no `Option`), so a job without one does not compile; the job runs inside `tenancy::within`, and a job given the wrong company touches nothing (`a_scan_job_for_the_wrong_company_touches_nothing`).
- [x] Reading, updating or moving a row into another company fails in the database even when the app's check is bypassed in a test (`tests/tenancy.rs`: read by ID, insert and move into another company, a version or upload pointing at another company's document).
- [x] Company A asking for company B's Document ID gets the same 404 as a missing ID, with no wording difference (`another_companys_document_is_not_found_like_a_missing_one`: B's ID, a random ULID, a lowercase copy and malformed IDs give identical 404 pages). Timing is not measured; both cases run the same single query and branch, because row-level security removes B's row before the app sees it.
- [x] The migration check fails on a test table without row-level security (`company_tables_have_forced_row_level_security`, shown to fail with a throw-away migration in W0.8). Company tables are keyed by ULIDs, also checked from the catalog (`company_keys_are_ulids`).
- [x] The app's database login has no superuser or `BYPASSRLS` right (tested). Roles come from `database/provision.sql`; `db:check-login` refuses a login that is not `recordant_app` or could escape row-level security (`tests/database_login.rs`), and `scripts/check-managed-postgres.sh` provisions, migrates as an ordinary owner and logs in as `recordant_app` on every CI run.

**Done in:** commits `dd4ef97` to `4028559` on `main`. Each new test was shown to fail with the code it guards broken (TESTING.md §6).

**Tests:** isolation tests; database-level tests; migration check.

#### W1.3 — Login, verification, reset and lockout

**Status:** Done (the Security log row for a lock came with W1.10) · **Features:** F1.4 · **Decisions:** D-058, D-138 · **Depends on:** W1.2

**Objective:** Safe sign-in with email and password.

**Scope**
- Email and password sign-in; email verification before first use; password reset by an emailed link that works once and expires.
- Lockout and slow-down after repeated failures, per account and per IP address.
- Password rules: a minimum length and a check against common and breached passwords; no forced periodic changes.
- Messages never say whether an email address has an account.

**Acceptance criteria**
- [x] An unverified user cannot open company pages. Company routes sit behind `RequireVerifiedEmail`; the first link goes out when the person finishes signing in, and only it opens the pages (`tests/verification.rs`). A third route sweep signs in an unverified admin: every company route sends them to the notice (403 for JSON) and changes nothing; it failed with the middleware removed. A link works only for its own person, unchanged, for 60 minutes.
- [x] A reset link works once and expires (`tests/passwords.rs`): the same link a second time is refused and the page says so first; after 60 minutes it is refused (time travel). A reset signs out every session and does not sign in, so the second factor is still needed. A new password must be 12 to 64 characters, not common, not the email name or the app's name, and not in a breach (D-138); the tests failed with the rules removed and with the breach check blind.
- [x] Repeated failures lock the account for a set time (`src/lockout.rs`, `tests/lockout.rs`): 10 wrong passwords or codes within 15 minutes lock the address for 15 minutes from every IP address, even for the right password; one IP address gets 100 failures an hour; one client is slowed after 5 a minute; a reset lifts the lock. Each failed when its part was removed. The lock is a Security log row (W1.10, `tests/sign_in_log.rs`).
- [x] The sign-in and reset pages answer the same way for known and unknown addresses: the link request, a made-up token, a wrong password and a lock read the same (`known_and_unknown_addresses_get_the_same_answer`, `an_unknown_address_locks_and_reads_the_same`). A failed password check takes the same time either way (the framework checks a dummy hash).

**Tests:** feature tests; time-travel tests for expiry; the unverified route sweep.

#### W1.4 — Invitations

**Status:** Done. `src/invitations.rs`, the People page, the link page and the console's first-admin row (migration `0012`; `tests/invitation_records.rs`, `tests/invitations.rs`, `tests/invitation_links.rs`, `tests/people.rs`; design in `DESIGN.md`, `tests/browser/invitation-flow.cjs`). · **Features:** F1.2 · **Decisions:** D-124, D-145 · **Depends on:** W1.1, W1.3

**Objective:** Company admins bring users in by email.

**Scope**
- A minimal People page for admins: members and their roles, pending invitations, Invite, Re-send and Cancel (D-145). Role changes and deactivation came with W7.1.
- Invite by email with a name and a role, with a password re-entry; the link works once, for 7 days; re-sending replaces it; one pending invitation per address per company; at most 50 pending per company and 20 sends an hour per admin.
- The invited person checks their name and sets a password, then sets up two-step sign-in; someone who already has an account signs in to join, and the admin is never told which.
- Our staff invite a new company's first admin from the console.

**Acceptance criteria**
- [x] An expired or cancelled invitation can't be used (`a_link_works_for_seven_days`, `cancelling_ends_the_link`, `a_link_that_no_longer_works_says_so`).
- [x] Accepting an emailed invitation marks the address verified, as opening the link proves the mailbox (W1.3); the new password passes `GoodPassword` (D-138) (`a_new_person_accepts_and_sets_up_two_step_sign_in`, `joining_verifies_the_address_and_refuses_members_and_staff`).
- [x] Recordant staff send a new company's first admin invitation from the staff console (moved from W1.1; `staff_invite_the_first_admin_of_a_new_company`).
- [x] An invitation joins the person to the inviting company only (`a_new_person_accepts_once_and_joins_only_the_inviting_company`, and the route sweep in `tests/isolation.rs`).
- [x] Invitations sent, re-sent, accepted and cancelled are logged in the company's log, with who and what (`tests/invitations.rs`).

**Tests:** feature tests; isolation test (an invitation link for company A never grants company B).

#### W1.5 — Several companies per user and the company switcher

**Status:** Done. The last-used company (migration `0013`, `src/tenancy.rs`), the switch step (`src/http/handlers/switching.rs`), the old-tab guard (`src/http/middleware/company_tabs.rs`, `resources/js/lib/company.ts`) and the switcher in the sidebar (`tests/switching.rs`, `tests/invitation_links.rs`, the route sweep in `tests/isolation.rs`; design in `DESIGN.md`, `tests/browser/switch-flow.cjs`). Switches are Security log rows (W1.10, `tests/switch_log.rs`) · **Features:** F1.3 · **Decisions:** D-124, D-058, D-146 · **Depends on:** W1.4, W1.6

**Objective:** One login can belong to several companies, and every request works in exactly one of them.

**Scope**
- After signing in, a person lands in the company they worked in last (a last-used time on each membership, D-146).
- A company switcher: the company name at the top of the sidebar, for people in two or more companies, listing their other active companies (D-142, D-146).
- Every switch asks for a fresh second step (passkey or authenticator code, not a recovery code); wrong answers count toward the lockout; a switch lands on the new company's Inbox and ends any password re-entry (D-058, D-143).
- Open tabs from the old company stop working after a switch rather than showing mixed data: every page names its company, and a request from another company's page is refused and reloads into the current one.
- A suspended company leaves the switcher; someone working in it moves to their next company with a message. Joining from an invitation while in another company leads to the switch step.

**Acceptance criteria**
- [x] A user in companies A and B sees only A's data while in A, on every page and API response. The route sweep signs in the person who works for both and finds nothing of B in A's pages and JSON except B's own entry in her switcher; after a switch, B's records answer and A's are 404. Tests: `company_a_never_reaches_company_b`, `a_switch_asks_for_a_fresh_code_and_moves_every_page_to_the_other_company`.
- [x] Switching needs a fresh second step, and wrong answers count toward the lockout. A passkey or an app code, never a recovery code; five tries a minute; the tenth failure locks the address and signs the session out. Tests: `wrong_switch_steps_are_slowed_count_toward_the_lockout_and_the_tenth_signs_out`, `a_recovery_code_does_not_switch`, `a_passkey_switches_and_only_the_persons_own_answer_counts`.
- [x] A request from a tab still set to the old company is refused. A page visit or form reloads into the current company with a message; an upload gets a 409; a typed address opens in the current company. Tests: `a_tab_still_on_the_old_company_is_refused_and_reloads_into_the_current_one`.
- [x] After signing in, a person lands in the company they worked in last. Tests: `signing_in_lands_in_the_company_worked_in_last`.

**Tests:** isolation tests with a shared user.

#### W1.6 — MFA: authenticator app, passkeys, recovery

**Status:** Done · **Features:** F1.5 · **Decisions:** D-058, D-144 · **Depends on:** W1.3

**Objective:** Strong second factors, never SMS.

**Scope**
- Two-step sign-in for everyone, from the first sign-in (D-144): a passkey (recommended) or an authenticator app (TOTP, from the spike), as the second step after the password.
- Ten one-time recovery codes, shown once after the first setup; an email when one is used.
- The Account page's Two-step sign-in section: the app, named passkeys, recovery codes; every change needs a password re-entry; the last way in cannot be removed.
- Resets: `factors::reset_member` for company admins (on the People page since W7.1), and `mfa:reset <email>` for operators.

**Acceptance criteria**
- [x] A passkey and an authenticator app can both be enrolled and used: at the first sign-in either one, and both from the Account page (`tests/passkey_sign_in.rs`, `tests/account_passkeys.rs`, `tests/browser/passkey-flow.cjs`).
- [x] Each recovery code works once (`tests/recovery.rs`).
- [x] There is no SMS option anywhere: the only second steps are a passkey, an app and recovery codes. Tests: `the_challenge_page_offers_what_the_person_has`.
- [x] An admin without MFA cannot open admin pages: nobody gets past sign-in without a second step, and someone with one cannot skip it by setting up another (`tests/auth.rs`, `tests/passkey_sign_in.rs`).
- [x] Resetting another user's MFA needs a recent password re-entry (W1.9, D-143), is logged, and an admin cannot reset someone who belongs to another company (`tests/factors.rs`): `factors::reset_member` takes the proof only `reentry::require` gives; someone who also works for another company is left to `mfa:reset`.
- [x] Changes on the Account page need a re-entry, and the last way to sign in cannot be removed (`tests/account_passkeys.rs`, `tests/authenticator.rs`, `tests/recovery.rs`).

**Tests:** feature tests; WebAuthn test helper (`tests/support/passkey.rs`); the browser checks `two-step-flow.cjs` and `passkey-flow.cjs`.

#### W1.7 — Sessions

**Status:** Done · **Features:** F1.6 · **Decisions:** D-058, D-141 · **Depends on:** W1.3

**Objective:** Sessions end after 60 idle minutes or 12 hours in total.

**Scope**
- Idle and absolute limits; companies may set a shorter idle time.
- A user sees and ends their other sessions; a password change ends them all.

**Acceptance criteria**
- [x] Idle and absolute limits enforced (time-travel tests): 60 idle minutes in `tests/auth.rs` and `tests/time.rs`, 12 hours from sign-in in `tests/sessions.rs`.
- [x] A company's shorter idle time applies to its users (`tests/sessions.rs`; the setting screen came with W7.1, D-141).
- [x] Changing a password ends every other session: on the Account page (`tests/account.rs`), as the reset already did (`tests/passwords.rs`). The page also lists the person's signed-in devices and signs out the others behind their password (D-141).

**Tests:** feature tests.

#### W1.8 — Roles and abilities

**Status:** Done (the download route, exports and password re-entry move to the items that build them: W3.6, W5.4, W9.6, W10.7, W1.9, W7.1) · **Features:** F1.7 · **Decisions:** D-054, D-092, D-137 · **Depends on:** W1.2

**Objective:** Company-wide abilities, grouped into roles per company.

**Scope**
- Abilities: `use`, `download`, `export`, `admin`, and Inbox reviewer.
- Preset roles (for example Admin, Staff, Viewer) that a company can copy and change.
- One checking function used by every page, job and API route.

**Not in scope:** Folder access levels (W2.7).

**Acceptance criteria**
- [x] Abilities and preset roles per company (D-137). `roles` is a company table with forced row-level security; the database refuses an unknown ability, a repeated role name, another company's role for a member, and removing a role in use, each checked by its reason as the app role (`tests/tenancy.rs`). Every company gets Admin, Staff and Viewer; the migration moved existing members onto them, checked on a copy of the old data as an ordinary database user. The ability matrix (`tests/abilities.rs`) fails when a preset gains or loses an ability.
- [x] One checking function. Every company route finds its company through `abilities::require` (`src/abilities.rs`), which answers 403 when the role lacks the ability; Semgrep refuses `tenancy::current_company` in handlers (`recordant.company-only-through-abilities`, planted by check-the-checks). Each line of the route sweep names the ability its route needs, and a second sweep signs in someone whose role has no abilities: every company route answers 403 with that ability's message, even with the company's own ids, and changes nothing; it failed when an upload route used the old company lookup. Pages get `auth.can` for the current company. Jobs act for the system (the scan job), so a person's ability is checked at the route that starts one. Tests: `a_role_without_the_ability_reaches_nothing`.
- [x] Inbox reviewers (D-092): an Inbox item is seen and filed only by the person who captured it and by holders of `inbox_review`; for anyone else it is a 404 (`only_the_capturer_and_inbox_reviewers_see_an_item`, which failed with the check removed and with the wrong ability).
- [x] Role changes are logged with old and new values (`src/roles.rs`, `tests/roles.rs`): moving a member to another role and changing what a role allows each write one log row with both; an unchanged role writes none. Only admins change roles (403 otherwise), another company's members and roles are not found, and the last admin cannot be removed (422). The tests failed with the admin check and the last-admin rule removed.
- Moved: the 403 on the download route and the hidden button to W3.6, which builds downloads (pages already get `auth.can.download`); "a user without `export` cannot start an export" to W5.4, W9.6 and W10.7, which build exports; password re-entry for role changes to W1.9, and the role pages to W7.1.

**Tests:** feature tests; ability matrix test; the no-ability route sweep.

#### W1.9 — Password re-entry

**Status:** Done · **Features:** F1.11 · **Decisions:** R20 3.8, D-143 · **Depends on:** W1.3

**Objective:** Ask for the password again before dangerous actions.

**Scope:** password re-entry itself (`src/reentry.rs`, one shared dialog, `POST /confirm-password`), used now for role changes and for suspending a company in our staff console. A re-entry lasts 10 minutes from when it was made; a completed sign-in and the Account page's password checks also start the 10 minutes (D-143). The other dangerous actions get it in the work items that build them: permanent delete (W2.10), grant changes (W2.7), exports (W5.4, W9.6, W10.7), approving support access (W9.1), resetting someone's MFA (W1.6) and the role pages (W7.1).

**Acceptance criteria**
- [x] Each action W1.9 covers is refused without a recent re-entry: suspending a company is refused until the password is typed again, and again 10 minutes later. Tests: `suspending_a_company_needs_the_password_typed_in_the_last_ten_minutes`.
- [x] Role and ability changes (`roles::change_member_role`, `roles::change_abilities`) cannot be called without a recent re-entry: they take a proof that only `reentry::require` gives (moved from W1.8). Tests: `an_admin_adds_changes_and_deletes_a_role`, `changing_a_role_on_the_page`.
- [x] Failed re-entries count toward lockout, and the try that locks the address signs that session out (also on the Account page). Tests: `wrong_reentries_lock_the_address_and_sign_the_session_out`.

**Tests:** feature tests.

#### W1.10 — Security log

**Status:** Done (D-148) · **Features:** F1.12 · **Decisions:** D-060, D-147, D-148 · **Depends on:** W1.3, W2.4

**Objective:** Our own log of security events, separate from the client's Activity log.

**Scope:** sign-ins, failures, lockouts, MFA changes, refused access, company switches, staff console actions and (later) support access. No document content or search terms.

**Acceptance criteria**
- [x] Each listed event writes one row with time, user, company, IP address and device (`src/security.rs`; the origin from the `remember_origin` middleware). Sign-in in `tests/sign_in_log.rs`; how sessions end (12 hours, idle, other devices, the re-entry lock) in `tests/session_log.rs`; two-step changes, an admin's reset and `mfa:reset` in `tests/two_step_log.rs`; password changes, reset links and resets in `tests/password_log.rs`; refused access (the ability check's 403 with its ability, the console's 404 to non-staff, a tab of another company) in `tests/access_log.rs`; switches in `tests/switch_log.rs`. Changes write their row after the change and answer an error without it; a refusal stays refused and a failed write is reported. A refusal found inside a company's transaction is logged after the rollback (`abilities::within_requiring`), since a row written inside would roll back with it; a Semgrep rule refuses a Security log write inside a transaction, and another any `recordant::security` app-log line. Each row failed its test when removed. Not logged: the framework's 60-minute idle expiry, which forgets the session before any code sees it, and a wrong password at a re-entry that does not lock (not in D-148's list).
- [x] A sign-in lock (W1.3) writes a row (moved from W1.3). `src/http/handlers/auth.rs` writes every password and second step, right or wrong, the lock, the sign-in and the sign-out (`tests/sign_in_log.rs`); each row failed its test when removed. No session starts without its row. A request refused by the rate limit writes none: a flood would write one per request, and the failures that led to the limit are logged.
- [x] Every staff console action writes a row naming the staff member and the company: create, suspend, reactivate, invite the first admin, re-send, cancel, and `staff:create` (`tests/console_log.rs`); an action without its row answers an error (moved from W1.1).
- [x] No row holds a document name, detail value or search term (scanned by a test): `tests/log_markers.rs` scans every column of every row for markers in titles, filenames, details, reasons, names and addresses, and a failed sign-in's typed address and password. Rows hold ids and a reason from a fixed list only. Search terms join the scan when search is built.

**Tests:** feature tests. **Follow-up:** copy outside the database and retention in W5.5.

#### W1.11 — Isolation test suite and route sweep

**Status:** Done (blocking merges waits for branch protection, Q1) · **Features:** F1.14 · **Decisions:** D-052, D-135, RK-77 · **Depends on:** W1.2

**Objective:** An automatic proof, on every change, that company A never sees company B.

**Scope**
- Two-company fixtures with matching data shapes and look-alike names.
- A route sweep: every route is called as company A with company B's IDs and must answer 404 or an empty result.
- A check that fails when a new route is not in the sweep.
- A guard for `users` (no row-level security, because a user can belong to several companies): a scoped view or a lookup function, with a test that one company cannot list another's users (moved from W1.2 and Q5).
- The suite runs in continuous integration and blocks merging and releases.

**Acceptance criteria**
- [x] Removing a company filter in a test branch makes the suite fail. The sweep (`tests/isolation.rs`) signs in a person who works for two look-alike companies (`app::testing::look_alike`), working in the first. Her records in the second pass every "created by this user" filter, so only the company filter keeps them out: with it removed, her second-company item appeared in the first company's Inbox and the sweep failed. `scripts/check-the-checks.sh` plants that break on every run of the check-the-checks workflow. It also failed when an upload route answered 403 instead of 404.
- [x] Adding a route without adding it to the sweep fails the build (`every_route_is_in_the_sweep`, which reads the framework's own route table; also planted by check-the-checks). Each route is `ForeignIds` (every id of the other company gives 404, and none of its rows change), `OnlyOwn` (the page shows the company's own data and nothing of the other's, even given the other's ids) or `NoCompanyData` with a written reason.
- [x] One company cannot list or read another company's users, tested as the app role (`a_company_sees_only_its_own_users`; the managed check with the real `recordant_app` login). `users` now has forced row-level security: inside a company only its members; with no company set (sign-in) anyone. Semgrep keeps unguarded `users` queries in sign-in code (D-135). Writing it found that a policy subquery calling `app_company_id()` broke sign-in, because the planner evaluates it early; the check is a PL/pgSQL function instead.
- [x] The suite runs on every pull request, and on every push to `main` (`.github/workflows/ci.yml`). It does not block merging yet: that needs branch protection on `main`, planned before Gate A (Q1).

**Tests:** the suite itself.

#### W1.12 — Time handling

**Status:** Done (exports carry their own criterion: W5.4, W7.3, W10.7) · **Features:** F1.15 · **Decisions:** D-063, D-121 · **Depends on:** W0.8

**Objective:** Times are stored once, correctly, and shown in Philippine time.

**Scope:** `timestamptz` in UTC everywhere; display in Asia/Manila; date-only fields stored as dates; an alert when the server clock drifts more than 1 second (W7.6).

**Acceptance criteria**
- [x] A schema check finds no `timestamp without time zone` columns (`timestamps_carry_a_time_zone`, now with no exceptions). It found a real bug: the framework's own tables (users, sessions, cache, queue) had such columns, and the framework sends times as `timestamptz`, so on a server set to Asia/Manila their times read back eight hours late. `tests/time.rs` failed by exactly 28,800 seconds before migration `2026_12_11_000002` converted them. CI's PostgreSQL now runs in Asia/Manila time (checked by the job); local runs stay on UTC, so both settings are covered.
- [x] Pages show Manila time. Every time goes through `resources/js/lib/format.ts`, which uses Asia/Manila whatever the viewer's computer is set to and refuses a time without an offset; its unit tests run in UTC (`npm test`, Node's own test runner), and the Semgrep rule `recordant.times-shown-through-format` fails the build on `toLocaleString`, `Intl.DateTimeFormat` or `getHours()` anywhere else. Both were shown to fail on a planted break. Tests: `resources/js/lib/format.test.ts`.
- Moved, not done here: "exports state the time zone". No export exists yet, so each export item carries it as its own criterion (W5.4 Activity CSV, W7.3 company export, W10.7 reports).

**Tests:** schema check; feature tests.

---
### Stage 2 — Documents, Versions, types, Folders and permissions

Goal: Documents can be created, versioned and protected. The log writer (W2.4) is built here, before any download or preview exists (D-104). **Ends with:** a user can create a Document in a Folder, add Versions, mark one Official, and only permitted people can see it.

#### W2.1 — Core Document model

**Status:** Done (D-149). Migration `0020`, `src/versions.rs`, the storage receipt in `src/storage.rs`; storage keys keep their format until W3.1 · **Features:** F2.1 · **Decisions:** D-035, D-075, D-149; ADR 0004 · **Depends on:** W1.2

**Objective:** The tables everything else rests on: Document → Versions → Original file and Derived files.

**Scope**
- Tables for Documents, Versions, Original files and Derived files, all company-scoped with composite keys.
- Versions and Original files are write-once: database triggers refuse updates and deletes, except by the purge role (D-101).
- An Original file records its SHA-256, size, media type and storage key; the row is written only after the object exists in storage ("object before row", D-075).

**Acceptance criteria**
- [x] Updating or deleting a Version or Original-file row as the app role fails in the database: no grant for it, and a trigger stops even the schema owner; only the purge role may remove them (`tests/tenancy.rs`). A Version without its Original file is refused as it is written, and an Original file without its Version at commit, also as the app's own database login after the guard clears the company (migration `0021`); a Version's number comes from its Document's counter, so no number is used twice (`tests/versions.rs`).
- [x] A Version cannot point at another company's Document (database test): the Document that gives the number must be the company's own, and the reference includes the company (`tests/tenancy.rs`, `tests/schema.rs`).
- [x] A Derived file always names the Version it came from, of its own company, one of each kind, made again but never changed (`tests/versions.rs`). Object before row: the scan job records a Version only with the receipt `Storage::put_original` gives once the file is stored, and a file storage refuses is never recorded (`tests/uploads.rs`); a Semgrep rule keeps Version writes in `versions::add`. Each check failed when its rule was removed.

**Tests:** database tests; isolation tests.

#### W2.2 — Version states, Official marking and Drafts

**Status:** Done (D-150) · **Features:** F2.2, F2.3, F2.4 · **Decisions:** D-036, D-037, D-038, D-150 · **Depends on:** W2.1, W2.4, W2.7

**Objective:** It is always clear which Version is the official one.

**Scope**
- States: Draft → Official → Superseded, plus Withdrawn (reason required). At most one Official Version, enforced by a unique partial index.
- Only Manage holders mark Official, withdraw or restore, with an optional note; every change is logged.
- A later upload is a Draft that shows "based on vN".
- A Superseded Version can be restored to Official.

**Acceptance criteria**
- [x] Two Official Versions of one Document cannot exist (database test). Tests: `a_document_has_at_most_one_official_version`, `a_document_never_has_two_official_versions`.
- [x] Withdrawing without a reason is refused. Tests: `only_the_official_is_withdrawn_and_only_with_a_reason`.
- [x] A Contribute holder cannot mark Official (403). Tests: `only_manage_on_the_folder_marks_or_withdraws`.
- [x] Each state change writes a log entry with old and new state. Tests: `a_manager_marks_official_withdraws_and_restores`.

**Tests:** feature tests; database tests. Built as `tests/version_states.rs` (the database's moves, checked by reason as the app's role), `tests/version_marking.rs` (the routes, with look-alike companies) and a filing test in `tests/inbox.rs`, with the concurrency check in `scripts/check-managed-postgres.sh`. The buttons, and "based on vN" on screen, are on the Document page (W2.13).

#### W2.3 — Document types: presets and custom types

**Status:** Done (D-153) · **Features:** F2.5, F2.6 · **Decisions:** D-023, D-024, D-071, D-153 · **Depends on:** W2.1

**Objective:** Documents have types that fit Philippine paperwork, and companies can add their own.

**Scope**
- The 22 general Philippine presets (Sales Invoice, Invoice (purchase), Payment Receipt with the "OR" alias, BIR 2307, SEC GIS, Mayor's Permit, Contract and the rest) loaded as setup data.
- Companies rename presets and add types; each type can have type-specific fields (text, number, amount, date, choice).
- Aliases per type (used by search in W4.5).

**Acceptance criteria**
- [x] A new company starts with the 22 presets (and every existing company got them). Tests: `every_company_has_its_own_presets`.
- [x] Renaming a preset in company A doesn't change it in company B. Tests: `a_change_in_one_company_leaves_the_other_alone`.
- [x] A custom field appears on Documents of that type only: filing offers and stores only the chosen type's fields, and a Document of another type, or with no type, holds none. Tests: `type_details_hold_only_the_types_fields_each_fitting_its_kind`, `filing_keeps_the_values_of_the_types_fields`.

**Tests:** feature tests; isolation tests. Built as `tests/document_types.rs` (the presets, aliases and fields in the database, checked by reason as the app's role), `tests/document_type_changes.rs` (the Document types page's routes: admins only, limits, retiring instead of deleting what is used, and the Activity log entries, with look-alike companies), filing tests in `tests/inbox.rs`, a line in the route sweep for every route, the concurrency check in `scripts/check-managed-postgres.sh` (two types named alike at once) and the browser check `tests/browser/document-types-flow.cjs`.

#### W2.4 — Log writer and "no log, no access"

**Status:** Done. Built as machinery before W2.1's Versions and any download, preview or log page; each part is tested directly, and the end-to-end checks move to the items that build those screens: the refused download to W3.6, the log page to W5.4 (D-147). The Security log's events move into it with W1.10; who sees what follows folder levels with W2.7; exports are logged by the items that build them · **Features:** F5.1–F5.6 · **Decisions:** D-060, D-061, D-063, D-101, D-147, R20 7.5 · **Depends on:** W2.1

**Objective:** Every event is logged by our own small log writer, and nothing is served if its log entry can't be written.

**Scope**
- One log-writing service used by all code; the event list in [Section 09](sections/09-audit-trails-and-integrity.md).
- Two logs: the client's Activity log and our Security log; no document content or search terms in either.
- Downloads and exports logged one by one; views grouped per person, per Version, per 10 minutes.
- Who sees what: changes for Contribute and above; views, IP addresses and devices only for Manage holders and admins.
- "No log, no access": a download or preview is refused if the log write fails.
- Insert-and-read-only database user for log tables, blocking triggers, and a separate purge user for exit and erasure.

**Acceptance criteria**
- [x] With the log table made unwritable in a test, no receipt is given, so nothing can be served; the download itself is checked in W3.6 (D-147). Tests: `with_the_log_unwritable_no_receipt_is_given`.
- [x] Ten views by one person of one Version in 10 minutes make one log entry. Tests: `ten_views_of_one_version_in_ten_minutes_make_one_entry`.
- [x] `UPDATE` and `DELETE` on log tables fail for the app role (`tests/tenancy.rs` for the Activity log and its payloads, `tests/security_log.rs` for the Security log, which the app cannot read either).
- [x] A View-only user does not see IP addresses or views in the log (the log's read function; the page in W5.4, D-147). Tests: `each_person_sees_only_what_their_role_and_documents_allow`.
- [x] No log row contains a search term (test): `tests/log_markers.rs` plants markers in every text an event carries and scans every column of both logs; search does not exist yet, so the item that builds it adds its events to that test with search terms as markers (D-147).

**Tests:** feature tests; database tests. **Follow-up:** hash chain and digest in W5.1–W5.2.

#### W2.5 — Details and details history

**Status:** Done (D-156) · **Features:** F2.7, F2.8 · **Decisions:** D-043, D-071, D-156 · **Depends on:** W2.3, W2.4

**Objective:** Each Document carries typed details that can be filtered and sorted, with every change on record.

**Scope**
- Standard details: document date, reference number, amount (with currency), expiry date, event date. Plus type-specific details from W2.3.
- Details belong to the Document, not to a Version; every change logs old and new values.
- Filters and sorting on standard details in Folder lists.

**Acceptance criteria**
- [x] Amounts are stored as exact decimals with a currency, not floating point. Tests: `the_database_keeps_amounts_exact_and_holds_the_limits`.
- [x] Changing a detail writes a log entry with old and new values. Tests: `a_contributor_changes_details_and_only_changes_are_logged`.
- [x] A Folder list can be filtered by date range and sorted by amount. Built and tested as the list's query (`document_list::page`); the screen, the edit form and the history panel are W2.13's (D-156, D-158). Tests: `a_list_is_filtered_by_date_range_and_sorted_by_amount`.

**Tests:** feature tests. Built as `tests/details.rs` (the limits and the count of changes in the database, checked by reason as the app's role; the route at each access level with look-alike companies; stale pages, form errors, changing the type, retired fields and options, the log entries and who reads them), `tests/document_lists.rs` (each filter and sort, paging, and who sees the list, with look-alike companies), a filing test in `tests/inbox.rs`, the new event in `tests/log_markers.rs`, a line in the route sweep, and the new inputs in the browser check `tests/browser/inbox-flow.cjs`.

#### W2.6 — Paper original, revision label, expiry and sensitivity

**Status:** Done (D-157) · **Features:** F2.9, F2.10, F2.11, F2.12 · **Decisions:** D-026, D-035, D-038, D-098a, D-157 · **Depends on:** W2.5

**Objective:** Record the facts about a Document that matter in an office: where the paper is, its revision, whether it has expired and how sensitive it is.

**Scope**
- Paper original: kept? where? custodian? on every Document type.
- Revision label and Issue status ("Rev C", "For Construction"), separate from Official.
- "Expired" badge from the expiry date (a badge, not a state).
- Sensitivity label: Public, Internal, Confidential, Sensitive personal information. It suggests a Folder and **never grants access**.

**Acceptance criteria**
- [x] A Document past its expiry date shows "Expired" and keeps its Version state. Built and tested on the server (a Document's details and each row of a Folder's list say it, from the day after in Manila); the badge on screen is W2.13's (D-157). Tests: `a_document_has_expired_from_the_day_after_in_manila`.
- [x] Changing the sensitivity label changes nobody's access (test). Tests: `a_label_changes_nobodys_access`.
- [x] Paper-original fields are on every Document type, including custom ones. Tests: `the_database_keeps_them_on_every_type_and_refuses_what_does_not_fit`.

**Tests:** built as `tests/paper_and_expiry.rs` (the paper original and label in the database on every kind of type, checked by reason as the app's role; changing them, stale pages, the entries; the day a Document expires in Manila), `tests/sensitivity.rs` (nobody's access changes with a label; the presets' defaults; choosing, hiding and losing a suggested Folder, with look-alike companies), `tests/version_labels.rs` (who may label which Version, issue statuses, the entries, Trash, and the database's own refusals), one test each in `tests/inbox.rs`, `tests/document_lists.rs` and `tests/document_type_changes.rs`, the erasure in `tests/permanent_delete.rs`, the new events in `tests/log_markers.rs`, two lines in the route sweep, unit tests in `resources/js/lib/sensitivity.test.ts`, and the browser checks `inbox-flow.cjs` and `document-types-flow.cjs`.

**Tests:** feature tests.

#### W2.7 — Folders and access levels

**Status:** Done (D-151) · **Features:** F2.15, F2.16 · **Decisions:** D-053, D-093, D-151; ADR 0006 · **Depends on:** W2.1, W1.8

**Objective:** Folders alone decide who can open a Document.

**Scope**
- A Folder tree; each Document lives in one Folder.
- Grants of View, Contribute or Manage to roles or users. Subfolders inherit, unless marked Restricted.
- The access check runs inside database queries (a permitted-Folders set), so lists and counts are filtered, not trimmed afterwards.
- No per-Document permissions.

**Acceptance criteria**
- [x] A user with View on a Folder opens its Documents; without it they get 404. (No page shows a Document yet; the check every Document route will use, `access::within` with `gate.document`, is proven level by level in `tests/folder_model.rs`, and the Activity log's reader already uses it.)
- [x] A Restricted subfolder does not inherit its parent's grants. Tests: `each_folder_follows_the_right_list`, `a_folder_inside_follows_the_one_above_unless_restricted`.
- [x] Moving a Document to another Folder changes who can see it immediately. Tests: `moving_a_document_changes_who_can_open_it_at_once`.
- [x] Every grant change is logged and needs password re-entry. Tests: `access_changes_need_a_reentry`, `a_manager_gives_changes_and_removes_access`.

**Tests:** feature tests; access-matrix test across roles, users and inheritance. Built as `tests/folders.rs` (the database), `tests/folder_pages.rs` and `tests/folder_changes.rs` (the routes), `tests/folder_model.rs` (the matrix, and seeded random runs compared with a model of the rules) and `tests/browser/folder-flow.cjs`.

#### W2.8 — Confidential folders

**Status:** Done (D-152) · **Features:** F2.17 · **Decisions:** D-055, D-152 · **Depends on:** W2.7, W2.4

**Objective:** Some Folders are closed even to company admins.

**Scope:** admins don't see a Confidential folder's contents. An admin can add themselves, which is logged and announced to the folder's Manage holders.

**Acceptance criteria**
- [x] An admin without a grant gets no Documents, counts or search results from a Confidential folder. (`folder_access()` gives admins no level there, so every list, count and check that joins it leaves it out: the Folders page, the filing picker, moves, Version routes and the Activity log, in `tests/confidential_pages.rs`. There is no search yet; W4's search joins the same function, and D-068's leak test covers it.)
- [x] An admin adding themselves creates a log entry and a notice to the Manage holders. (`folder.admin_added_themselves`, and until the notification centre (W10.5) an email to each Manage holder, or the other admins when there is none.) Tests: `an_admin_who_adds_themselves_is_logged_and_announced`.

**Tests:** feature tests; leak test (counts and empty states). Built as `tests/confidential_folders.rs` (the database), `tests/confidential_pages.rs` (the routes, the notice and the leak test), Confidential steps in the model-based test (`tests/folder_model.rs`), a Confidential folder in the look-alike pair for the route sweep, and `tests/browser/confidential-flow.cjs`.

#### W2.9 — "Why can I see this?", "Who can see this?" and no hints

**Status:** Done (D-154) · **Features:** F2.18, F2.19 · **Decisions:** D-020, D-056, D-154 · **Depends on:** W2.7, W2.8

**Objective:** Users can understand access, and nothing reveals what they can't open.

**Scope**
- Panels on each Document and Folder: "Why can I see this?" (the grant that applies) and "Who can see this?" (shown to Manage holders).
- No hints: lists, counts, snippets, panels, previews, the log and empty states reflect only what the viewer may open.

**Acceptance criteria**
- [x] A Folder with 10 Documents, 3 of them in a Restricted subfolder the viewer can't open, shows 7 everywhere: the Folders page and both panels, the filing picker, the Activity log and the Version and Document routes. (Search, previews and the Document page bring their own leak tests.) Tests: `ten_documents_three_hidden_show_as_seven_everywhere`.
- [x] An empty state reads the same whether nothing exists or nothing is visible. Tests: `an_empty_state_reads_the_same_whether_nothing_exists_or_nothing_is_visible`.
- [x] "Who can see this?" lists roles and users that match the access check. (Both read the same rows, and the model-based test compares them after every random step. The Document page, W2.13, draws the panels.) Tests: `everyone_who_can_open_it_is_for_those_who_manage_it`, `random_folders_and_grants_follow_the_rules`.

**Tests:** feature tests; leak tests. Built as `tests/no_hints.rs` (the acceptance example and the empty states in look-alike companies, and both panels' answers for a Folder and for a Document), both panels compared with the model in `tests/folder_model.rs`, the panels' words in `resources/js/lib/folders.test.ts`, and the browser check `tests/browser/access-flow.cjs`.

#### W2.10 — Trash and permanent delete

**Status:** Done (D-155) · **Features:** F2.13 · **Decisions:** D-041, D-082, D-155 · **Depends on:** W2.2, W1.9

**Objective:** Mistakes can be undone, and permanent deletion is rare and on record.

**Scope**
- Restorable Trash with no automatic purge.
- Permanent delete: company admin only, password re-entry, a reason and a category (clean-up/mistake, disposal, data-subject erasure; see W7.4).
- An Official Version can't be deleted, only withdrawn.

**Acceptance criteria**
- [x] A trashed Document can be restored with its Versions and details. (The Move to Trash buttons are on the Document page, W2.13.) Tests: `a_document_goes_to_trash_whole_and_comes_back_as_it_was`.
- [x] Nothing leaves Trash without an admin action. Tests: `the_app_deletes_and_blanks_nothing_directly`, `a_permanent_delete_needs_all_of_it`.
- [x] Permanent delete without a reason and category is refused. Tests: `a_permanent_delete_needs_all_of_it`.
- [x] Deleting an Official Version is refused with a message to withdraw it instead. Tests: `a_version_goes_to_trash_and_comes_back_in_its_state`.
- [x] Permanent delete without a recent password re-entry is refused (W1.9, D-143). Tests: `a_permanent_delete_needs_all_of_it`.

**Tests:** feature tests. Built as `tests/trash_rules.rs` (what the database refuses, as the app), `tests/trash.rs` (to Trash and back, in look-alike companies), `tests/permanent_delete.rs` (the delete, its entry, the erasure and the file job), a sweep line for every route, the page's words in `resources/js/lib/trash.test.ts`, the permanent delete and two moves at once as the app's own login in `scripts/check-managed-postgres.sh`, and the browser check `tests/browser/trash-flow.cjs`.

#### W2.11 — Signed PDFs left untouched

**Status:** Done (D-159) · **Features:** F2.14 · **Decisions:** D-031, D-049, D-159 · **Depends on:** W2.1

**Objective:** Signed or e-notarised PDFs are never rewritten.

**Scope:** detect PDF signatures on arrival; mark the Version as signed; every later step (OCR, PDF/A) writes Derived files only.

**Acceptance criteria**
- [x] A signed test PDF keeps its exact hash after the whole pipeline runs. (Five signed samples, compared byte for byte in storage after everything the pipeline does today; each later step that reads files adds itself to the same test.) Tests: `a_signed_pdf_keeps_its_exact_bytes_through_the_pipeline`.
- [x] Signed PDFs get a text sidecar, never an OCR layer inside the file. (The database refuses a PDF made from a signed or unchecked one and takes its text beside it; W4.1 proves it again with real OCR, D-159.) Tests: `no_pdf_is_made_from_a_signed_or_unchecked_pdf`.

**Tests:** pipeline test with signed sample PDFs. Built as `tests/signatures.rs`, with the samples in `tests/files/`, and a step in `tests/browser/inbox-flow.cjs`.

#### W2.12 — Saved filters

**Status:** Done 2026-12-22 (D-160) · **Features:** F2.20 · **Decisions:** D-110d, D-160 · **Depends on:** W2.5

**Objective:** Users keep the filters they use often.

**Scope:** save, name and share filters within a company; a built-in filter "Documents with no Official version".

**Acceptance criteria**
- [x] A saved filter shows only Documents the current viewer may open, whoever saved it. Tests: `a_shared_filter_shows_each_viewer_only_what_they_may_open`.
- [x] The built-in filter is on every company. Tests: `every_company_has_the_built_in_filters`.

**Tests:** feature tests; leak test.

#### W2.13 — Document page and Folder list screens

**Status:** Done (D-158) · **Features:** F2.21 · **Decisions:** D-111–D-114, D-119, D-158 · **Depends on:** W2.2, W2.5, W2.9

**Objective:** The two main screens, built from the agreed sketches ([design/screens/](design/screens/)) with shadcn/ui.

**Scope:** Document page (Versions, details, paper original, panels, log); Folder list (filters, sorting, saved filters). Keyboard use, WCAG 2.2 AA, phone layouts.

**Acceptance criteria**
- [x] Both screens match the sketches' layout and content. (Everything in them that exists: previews and downloads, fingerprint checks, Links and Search join with their own items, D-158.) No test: they are compared by eye.
- [x] An automated accessibility check (for example axe) reports no serious issues. (axe-core, on every state the browser checks reach, at desktop and phone size.) Tests: `tests/browser/document-flow.cjs`, `tests/browser/folder-list-flow.cjs`.
- [x] Both screens work with the keyboard alone and on a phone-sized screen. Tests: `tests/browser/document-flow.cjs`, `tests/browser/folder-list-flow.cjs`.

**Tests:** browser tests; accessibility check. Built as `tests/folder_list_page.rs`, `tests/document_page.rs` and `tests/new_versions.rs` with look-alike companies, and `tests/browser/folder-list-flow.cjs` and `document-flow.cjs`, which run in CI since Q7 (D-171). The filter buttons on the list come with W2.12.

---

### Stage 3 — Capture, file pipeline, virus scanning, previews

Goal: upload → scan → Inbox → filed → preview, with nothing visible before a clean virus verdict (D-047). **Ends with:** the full capture path works on real storage and a separate processing server.

Built on free tools first (D-187): development machines, GitHub and a stand-in for S3 storage. A box that needs real AWS storage, a separate server or staging stays open until there is an AWS account.

#### W3.1 — Storage layout and Original-file versioning

**Status:** Partly done (built and tried on the stand-in for S3; three checks wait for an AWS account, D-187) · **Features:** F3.16, F3.17 · **Decisions:** D-073, D-075, D-098c, D-100, D-188 · **Depends on:** W2.1

**Objective:** Files are stored safely, separately by class, and an accidental delete can be undone.

**Scope**
- Separate buckets: quarantine, originals, derived, exports, digests, ledger. Random object keys; no names or company data in keys.
- One storage key per bucket and role; the web role can write quarantine only (spike follow-up 2). CORS checked on real storage.
- "Object before row, row before delete"; a daily orphan sweep that reports and cleans objects with no row.
- Versioning on the originals bucket: accidental delete or overwrite recoverable for 35 days.

**Acceptance criteria**
- [ ] On the chosen storage, the web key is refused on the originals bucket. (It is on the stand-in, which holds each key to `scripts/storage_layout.py` as AWS would: `the_web_apps_key_starts_uploads_and_nothing_else` in `tests/storage.rs`. The same, and CORS, wait for an AWS account.)
- [x] An object key reveals nothing about the company or file. Test: `a_name_in_storage_says_nothing` in `tests/storage.rs`.
- [ ] A deleted original can be recovered within 35 days (tested on real storage). (It is on the stand-in, whose bucket keeps the 35 days: `a_file_deleted_by_mistake_can_be_brought_back` in `tests/storage.rs`. Waits for an AWS account.)
- [x] The orphan sweep finds a planted orphan. Test: `the_sweep_removes_what_no_version_names` in `tests/storage.rs`.

**Tests:** infrastructure tests on real storage; feature tests.

#### W3.2 — Browser and phone upload

**Status:** Done (D-191). `resources/js/lib/uploads.ts`, the uploads panel, the limits in `src/http/handlers/uploads.rs` · **Features:** F3.1, F3.2 · **Decisions:** D-016, D-045, D-046, D-098g, D-191 · **Depends on:** W3.1, W0.2

**Objective:** Anyone can capture from a browser or a phone, without installing anything.

**Scope**
- Resumable browser upload up to 1 GB per file, straight to quarantine (from the spike).
- SHA-256 computed by our worker, not trusted from the browser.
- A phone-friendly upload page; HEIC accepted; the phone's own scanner app is used for capture.

**Acceptance criteria**
- [x] A 1 GB file uploads on a throttled connection and resumes after a drop (spike follow-up 4). (`tests/browser/uploads-flow.cjs`: by itself, and no part that had arrived is sent again; the file in storage is the same, byte for byte.)
- [x] A file over 1 GB is refused before upload starts. (`a_file_over_1_gb_is_refused_before_it_is_sent`)
- [x] A HEIC photo from a phone uploads and reaches the Inbox. (`tests/browser/uploads-flow.cjs`, at a phone's size; the Stage 3 check tries real phones, W3.10.)

**Tests:** browser tests on desktop and phone sizes; worker tests.

#### W3.3 — Fail-closed pipeline and failure handling

**Status:** Done · **Features:** F3.3, F3.4, F3.5 · **Decisions:** D-047, D-048, D-193 · **Depends on:** W3.2, W3.5

**Objective:** Every file is checked before anyone can see it, and every failure ends safely.

**Scope**
- Quarantine → validate type and hash → ClamAV → promote to originals → process → Inbox.
- Scanner down: files wait; alert after 15 minutes. Infected: blocked; uploader and admins told. Corrupt files, timeouts, stale virus signatures and abandoned uploads all handled.
- Password-protected files held; a company admin may accept the risk (logged); "Encrypted" badge; no preview or search.

**Acceptance criteria**
- [x] The EICAR test file is blocked and never reaches the originals bucket. (`a_virus_stops_in_quarantine_and_people_are_told`)
- [x] With ClamAV stopped, files wait and an alert fires after 15 minutes; nothing is promoted. (`without_the_scanner_a_file_waits`, `we_are_told_when_files_wait_and_when_it_is_over`)
- [x] With signatures older than the limit, scanning stops and alerts. (`with_old_signatures_files_wait_and_we_are_told`)
- [x] An encrypted PDF is held until an admin accepts it, and then shows "Encrypted". (`a_file_with_a_password_waits_for_an_admin`)
- [x] An abandoned upload is cleaned from quarantine. (`what_is_left_behind_is_cleared`)

**Built:** `src/jobs/scan_upload.rs` asks the scanner before anything else and lets a file wait when there is no answer; `src/quarantine.rs` holds, accepts, refuses and releases; `src/jobs/clear_quarantine.rs` clears what is left behind every night; `src/alerts.rs` with `src/jobs/ask_scanner.rs` tells us when files wait, the scanner is silent or its signatures are old; "Held files" in an admin's Inbox; the commands `uploads:watch`, `scanner:ask`, `uploads:clear` and `upload:release` (migration 0050).

**Tests:** `tests/quarantine.rs`, `tests/antivirus.rs`, `tests/formats.rs`; `resources/js/lib/unchecked.test.ts`; `tests/browser/held-files-flow.cjs`.

#### W3.4 — File tools in isolation and file formats

**Status:** Done · **Features:** F3.6, F3.8 · **Decisions:** D-044, D-051, D-110f, D-186, D-190 · **Depends on:** W3.5

**Objective:** Risky file tools can't reach anything if a file attacks them, and every format has a defined treatment.

**Scope**
- Each tool (ClamAV, Gotenberg/LibreOffice, Tika, Poppler, Tesseract, libvips) in its own unprivileged container, with no network, and with time, memory and process limits. A separate ClamAV updater.
- Format matrix from D-044: full support for PDF, scans, Office, images (including HEIC and multi-page TIFF) and email; store-only for archives, CAD, audio/video and macro files; others rejected. SVG is accepted and shown only as a cleaned PNG; the text of Visio and draw.io files is read (D-186).

**Acceptance criteria**
- [x] A tool container has no network (connection attempt fails in a test). (`a_tool_can_reach_nothing`)
- [x] A file that makes a tool hang is stopped at the time limit and marked failed. (`a_tool_that_hangs_is_stopped_at_the_limit`, `a_page_that_never_ends_is_given_up`)
- [x] Each format in the matrix has a test file with the expected result. (`every_format_of_the_matrix_is_treated_as_agreed`)
- [x] An SVG with a script in it is shown only as a picture, and the SVG itself never opens in the browser (D-186). (`a_drawing_becomes_a_picture_and_none_of_its_code`, `every_kind_is_shown_or_says_why_not`, `a_download_is_the_file_itself_and_is_logged_each_time`)

**Tests:** container tests; format test set.

#### W3.5 — Processing server

**Status:** Partly done: all that needs no second server (D-187) · **Features:** F3.7 · **Decisions:** D-077, D-099, D-189 · **Depends on:** W0.3

**Objective:** Workers run on their own server, with their own settings and a limited database login (spike follow-up 1).

**Scope:** a separate server; its own settings file with no web secrets; a database login with only the rights the jobs need; network rules so the web server can't reach it directly.

**Acceptance criteria**
- [ ] The processing server holds no web session or app keys. *(Open until there is a server: the settings for it have none, `production:check --worker` refuses one, `each_unsafe_setting_of_the_worker_is_named`, and the worker is run without any in `tests/browser/processing-flow.cjs`. Ticked when that check passes on the server itself, W7.7.)*
- [x] The worker's database login can't read users' password hashes or MFA secrets. (`the_worker_reads_nothing_that_signs_people_in`; with a real login in `scripts/check-managed-postgres.sh`)
- [x] Stopping the web server doesn't stop processing, and the reverse. (`tests/browser/processing-flow.cjs`)

**Still open:** the server itself and the network rules between the two, with W7.7.

**Tests:** infrastructure checks; written record.

#### W3.6 — Previews and downloads

**Status:** Partly done (cloud-2): previews and downloads are built; the separate download domain with links of 5 minutes waits for an account (D-187) · **Features:** F3.9, F3.10 · **Decisions:** D-044, D-054, D-103, D-192 · **Depends on:** W3.4, W2.4

**Objective:** Users see files safely in the browser and download them only when allowed.

**Scope**
- Server-made page images for PDFs, images, Office files and email.
- Downloads from a separate download domain through a CDN, with 5-minute signed links, forced download and safe headers; permission and logging checked on every request.

**Acceptance criteria**
- [ ] A signed link stops working after 5 minutes. Waits for the CDN, and that for an account (D-187, D-192); until then no link stands alone.
- [x] A user who loses access can't use a link issued before. (`tests/downloads.rs`; again with the CDN)
- [x] Downloaded files come with `Content-Disposition: attachment` and `X-Content-Type-Options: nosniff`. (`tests/downloads.rs`)
- [x] Each download writes a log entry first (W2.4). (`tests/downloads.rs`)
- [x] With the log table made unwritable in a test, a download returns an error and no file (moved from W2.4, D-147). (`tests/downloads.rs`)
- [x] A user without `download` gets no download button (`auth.can.download`) and a 403 on the download route, through `abilities::require` (moved from W1.8). (`tests/downloads.rs`, `tests/browser/document-flow.cjs`)
- [x] A PDF, an Office file, a photo, an SVG, a text and an email each show on the Document page as pictures or text, and a file that cannot be shown says why. (`tests/pictures.rs`, `tests/browser/preview-flow.cjs`)
- [x] A page of a preview is given only to someone who may open that Version at that moment, once it is logged. (`a_page_is_given_as_its_file_is`)

**Tests:** feature tests; header checks.

#### W3.7 — Inbox, filing and capture record

**Status:** Done 2026-12-29 (D-247) · **Features:** F3.11, F3.12, F3.13, F3.15 · **Decisions:** D-031, D-036, D-092, D-111, D-112, D-247 · **Depends on:** W3.3, W2.2, W2.7

**Objective:** New captures wait in an Inbox until a person files them.

**Scope**
- Inbox list with a waiting count; filing panel beside the list; the next item is selected after filing (from the spike).
- Filing choice: Official record or Draft, defaulting per Document type.
- Capture record: who, when, which channel and device.
- Only the capturer and Inbox reviewers see an item; rejected items, and those left for the same file elsewhere (W3.8), are deleted after 30 days (logged).

**Acceptance criteria**
- [x] A user who is neither capturer nor reviewer sees no item and no count. (`tests/inbox.rs`, `the_menu_counts_what_waits_for_the_person` in `tests/inbox_items.rs`, `tests/pictures.rs` for its pages)
- [x] Filing puts the Document in the chosen Folder with the chosen state. (`filing_as_official_or_draft_sets_version_one` and `filing_needs_contribute_on_the_folder` in `tests/inbox.rs`)
- [x] A rejected item is gone after 30 days, with a log entry; so is one taken out of the Inbox. (`what_is_left_behind_is_cleared` in `tests/quarantine.rs`, `it_goes_for_good_after_30_days` in `tests/inbox_items.rs`, `tests/trash_rules.rs`)
- [x] The capture record is shown on the Document page. (`how_a_file_arrived_stays_with_it` in `tests/inbox_items.rs`; `tests/api.rs`, `tests/imports.rs` and `tests/templates.rs` for the other ways)

**Tests:** feature tests; browser test of the filing flow; leak test of the count.

#### W3.8 — Duplicates

**Status:** Done · **Features:** F3.14 · **Decisions:** D-042, D-056, D-070, D-194 · **Depends on:** W3.3

**Objective:** The same file isn't stored twice in a company.

**Scope:** same fingerprint → "link to existing" or "file anyway"; one stored copy per company; never matched across companies.

**Acceptance criteria**
- [x] Uploading the same file twice in a company offers the choice and stores one object. (`a_company_stores_the_same_file_once`, `the_notice_names_only_what_the_person_may_open`, `the_one_that_is_there_is_used_instead`)
- [x] The same file in two companies is stored twice and neither is told about the other. (`two_companies_never_share_a_file`, `a_duplicate_out_of_sight_changes_nothing`)
- [x] The duplicate notice names only a Document the uploader may open; otherwise it says nothing. (`the_notice_names_only_what_the_person_may_open`, `a_duplicate_out_of_sight_changes_nothing`, `managers_read_that_it_was_filed_again`)

**Built:** `src/duplicates.rs`: one stored file per content in a company, what the Inbox says of it, using the one that is there, and the entry its managers read; `access::same_file` decides who may know; a file sent on a Contact's or Project's page waits for the choice; "The same file as v1" on a Document; where a copy stays, before a permanent delete (migrations 0051 and 0052).

**Tests:** `tests/duplicates.rs`, `tests/same_file.rs`; `resources/js/lib/same-file.test.ts`; `tests/browser/duplicates-flow.cjs`; two items each left for the other in `scripts/large/at-once.cjs`.

#### W3.9 — Scanner guide

**Status:** Partly done, 2026-12-27: the guide is in the app; trying it with real devices waits for someone who has them · **Features:** F3.18 · **Decisions:** D-016, D-195 · **Depends on:** W3.2

**Objective:** A one-page guide to scanners and phone apps that work with Recordant. We don't supply scanners.

**Acceptance criteria**
- [ ] Guide tested with at least one desktop scanner and the built-in scanner apps on iPhone and Android. **Waits for the devices:** [SCANNER-TEST-RECORD.md](SCANNER-TEST-RECORD.md) says how, and has the rows to fill in.
- [x] Linked from the upload page. (`everyone_can_read_how_to_scan`, `tests/browser/scanning-flow.cjs`)

**Tests:** `tests/inbox.rs`, the isolation sweep, `tests/browser/scanning-flow.cjs`; [the test record](SCANNER-TEST-RECORD.md).

#### W3.10 — Stage 3 end-to-end check

**Status:** Partly done (2026-12-30): everything but the run on staging, which waits for a server (D-187) · **Features:** all of Stage 3 · **Depends on:** W3.1–W3.9

**Objective:** Prove the whole capture path on staging, on real storage and a separate processing server.

**Acceptance criteria**
- [x] A browser test uploads a PDF, a phone photo and an Office file; each passes the scan, reaches the Inbox, is filed, and shows a preview. (`tests/browser/whole-way-flow.cjs`, with the real virus scanner and file tools, on every push to `main`.)
- [x] The EICAR file is blocked in the same run. (`tests/browser/whole-way-flow.cjs`)
- [x] The run's log entries match the steps taken. (`tests/browser/whole-way-flow.cjs`: those steps and no others)
- [ ] The same passes on staging, on real storage and a separate processing server, and a written record says so.

**Tests:** browser test on staging; written record.

---
### Stage 4 — OCR and search

Goal: search inside every scan, and only what you may see. **Ends with:** scans are read on our own servers and found by words, identifiers and filters, with no leaks across Folders.

The reading engine is PaddleOCR, on our own servers (D-185, D-201). Docling joins it with the first item that uses tables or charts. The searchable PDF (W9.5) is made from what it read (D-213).

#### W4.1 — OCR pipeline

**Status:** Done 2026-12-27 (D-201) · **Features:** F4.1, F4.2, F4.4, F4.5, F4.11 · **Decisions:** D-026, D-031, D-044, D-049, D-185, D-201 · **Depends on:** W3.4

**Objective:** Read the text of every scan and photo on our own servers, without changing the Original file.

**Scope**
- Self-hosted engine: PaddleOCR's small model reads English, Filipino and Cebuano without a setting (D-201).
- What is read: scanned PDFs, phone photos, JPEG/PNG/HEIC and multi-page TIFF. PDFs, Office files, emails, notes and Visio and draw.io files that already contain text use that text, with no OCR.
- Text stored page by page in the database, apart from the file (D-201); the Original file is never changed.
- Signed PDFs get a text sidecar only.
- No cloud OCR: documents never leave our servers for reading.

**Acceptance criteria**
- [x] A scanned Filipino and English page is searchable after processing (`what_was_read_is_found`).
- [x] A text PDF skips OCR (checked in the job record: each page says whether its words are the file's or a picture's) (`a_scanned_page_is_read_and_the_file_stays`).
- [x] The Original file's hash is unchanged after OCR (`a_scanned_page_is_read_and_the_file_stays`).
- [x] A signed scan's text goes in a sidecar and the signed PDF keeps its hash, with real OCR (from W2.11, D-159). The sidecar is the database (D-201) (`a_signed_scan_keeps_its_every_byte`).
- [x] The engine containers have no network access (`a_tool_can_reach_nothing`).

**Tests:** pipeline tests with sample pages; hash checks.

#### W4.2 — Page clean-up and page confidence

**Status:** Done 2026-12-27 (D-202) · **Features:** F4.3, F4.8 · **Decisions:** D-202 · **Depends on:** W4.1

**Objective:** Straighten pages before reading, and record how sure the reader was.

**Scope:** pages that lie askew, on their side or upside down are read in the right order, without turning their picture (D-202); a confidence score stored per page (used by the "OCR quality low" flag, W9.4).

**Acceptance criteria**
- [x] A page scanned upside down or skewed by 5° reads as well as a straight one in the test set (`a_page_reads_the_same_however_it_lay`).
- [x] Every OCR'd page has a stored confidence score (`a_page_reads_the_same_however_it_lay`; the database refuses one without).

**Tests:** pipeline tests.

#### W4.3 — OCR queue, cap, re-run and page meter

**Status:** Done 2026-12-27 (D-203) · **Features:** F4.6, F4.7, F4.9, F4.10 · **Decisions:** D-077, D-097, D-098k, D-099, D-203 · **Depends on:** W4.1

**Objective:** OCR keeps up, can't be swamped, and is measured.

**Scope**
- Queue on the processing server: new captures first, back-file scans after; retries; backlog shown to admins.
- A cap on indexed text per Version, set from benchmark throughput; a "partly searchable" badge beyond it.
- A company admin can re-run OCR (for example after the reader became better).
- Pages read per company per month.

**Acceptance criteria**
- [x] A new capture jumps ahead of a back-file batch in the queue (`a_new_file_goes_before_those_that_can_wait`).
- [x] A Version over the cap shows "partly searchable" (`a_very_long_file_is_searchable_in_part`).
- [x] Re-running OCR replaces the Derived text and is logged (`an_admin_has_a_version_read_again`).
- [x] The page meter matches the number of pages processed in a test run (`the_pages_read_from_pictures_are_counted`).

**Tests:** worker tests; feature tests.

#### W4.4 — Search port and PostgreSQL adapter

**Status:** Done 2026-12-27 (D-204) · **Features:** F4.13, F4.14 · **Decisions:** D-064, D-065, D-121, D-204 · **Depends on:** W4.1, W2.7

**Objective:** One search interface with the access filter inside the query, so search can never show more than the user may open.

**Scope**
- A search port (interface) with a PostgreSQL full-text adapter; shared contract tests any later adapter must pass (W16.1).
- The access filter runs inside the query; counts and facets come from the same query.
- Coverage by access: View sees details and Official text; Contribute and Manage also see Drafts; encrypted files are found by details only.

**Acceptance criteria**
- [x] A word that appears only in a Draft is found by a Contribute holder and not by a View holder (`a_word_in_a_draft_is_for_those_who_contribute`).
- [x] Facet counts equal the number of results the user can open (`the_counts_are_what_the_person_can_open`).
- [x] The contract tests run against the PostgreSQL adapter in continuous integration (`tests/search.rs`, `what_is_closed_looks_like_what_is_nowhere` among them).

**Built:** `src/search.rs` is the one way in, and `Engine` is what another search engine would implement; `src/search/postgres.rs` is today's. Migration 0060 keeps the words beside the details and the pages, so a change shows at once.

**Tests:** `tests/search.rs` (the contract, leaks among it), `tests/search_page.rs`, `tests/schema.rs`; `scripts/large-database.sh` for its speed with 100,000 Documents.

#### W4.5 — Identifiers and type aliases

**Status:** Done 2026-12-27 (D-204) · **Features:** F4.15, F4.16 · **Decisions:** D-023, D-066, D-204 · **Depends on:** W4.4

**Objective:** People find Documents by the numbers they actually type.

**Scope:** TINs and invoice and receipt numbers normalised from details and OCR text, found with or without dashes or spaces; "OR" and "2307" become Document type filters.

**Acceptance criteria**
- [x] `123-456-789-000` and `123456789000` find the same Document (`numbers_are_found_with_or_without_dashes`).
- [x] Searching "OR" filters to Payment Receipts (`another_name_of_a_type_chooses_it`).

**Built:** numbers in groups are kept a second time as one word, in the same index, instead of in a table of their own (D-204).

**Tests:** `tests/search.rs`.

#### W4.6 — Snippets, filters and sorting

**Status:** Done 2026-12-27 (D-204) · **Features:** F4.17, F4.18 · **Decisions:** D-071, D-204, R20 5.9 · **Depends on:** W4.4

**Objective:** Results show where the words are, and can be narrowed.

**Scope:** snippets built in our code from per-page text, with page numbers; filters for Document type, Folder, dates, amount and status (Contact and Project filters arrive with W6.3).

**Acceptance criteria**
- [x] A snippet shows the matching words and the page number (`a_search_is_answered_on_its_page`).
- [x] Each filter narrows results correctly and combines with the others (`each_filter_narrows_the_results`).

**Built:** the Search page (`resources/js/pages/Search.tsx`), in the menu for everyone, with the Contact and Project filters of W6.3.

**Tests:** `tests/search.rs`, `tests/search_page.rs`, the unit tests in `src/search/snippets.rs`; `resources/js/lib/search.test.ts`; `tests/browser/search-flow.cjs`.

#### W4.7 — Search privacy and measurements

**Status:** Done 2026-12-27 (D-205) · **Features:** F4.19, F4.20 · **Decisions:** D-064, D-067, D-205 · **Depends on:** W4.4

**Objective:** Search terms are never kept, and search speed is watched.

**Scope:** no suggestions; terms never stored or logged; only daily counts. Measured: time per search, zero-result rate, searchable-text size, compared against the D-064 triggers for moving to a search engine (W16.1).

**Acceptance criteria**
- [x] A search for a unique test word leaves no trace of it in logs, database or metrics (`what_was_typed_is_in_no_table_and_no_log`, also when the search fails).
- [x] The measurements appear on an internal dashboard: the staff console's Search page (`our_staff_see_how_search_does`).

**Built:** counts per company and day, written by the database alone (`database/sql/0061_search_counts.sql`); the nightly `search:measure`; the Search page of the staff console; and `db:check-login` names a database whose own log would keep what people type.

**Tests:** `tests/search_counts.rs`, `tests/database_login.rs`; `resources/js/lib/search-watch.test.ts`; `tests/browser/search-counts-flow.cjs`.

#### W4.8 — OCR benchmark and search-and-leak test

**Status:** In progress (D-206): the leak test and the program are done; the benchmark waits for its pages (CT-10) · **Features:** F4.12, F4.21 · **Decisions:** D-050, D-068, D-206 · **Depends on:** W4.3, W4.6, CT-10

**Objective:** Prove reading and search are good enough, and that search leaks nothing.

**Scope**
- OCR benchmark: 240 pages with no client documents; the main score is the keyword-hit rate; the owner sets the pass bar.
- Search test: Taglish, typos and identifier formats.
- Leak test: a word that exists only in a Confidential folder must look identical to a word that doesn't exist (results, counts, timing within noise, empty state).

**Acceptance criteria**
- [ ] Benchmark run and scored; the result recorded against the owner's pass bar.
- [ ] Search test passes its written cases. On made-up pages it does (`pages_are_read_and_found_again`): Taglish words, names and numbers however they are written. Typing mistakes are answered with what was meant (W9.4). Open: the same on the benchmark's pages.
- [x] Leak test passes: the same results, counts, page and time (`what_is_closed_looks_like_what_is_nowhere`, `a_closed_word_gives_the_page_of_a_word_that_is_nowhere`, `an_answer_leaves_at_whole_steps`).

**Built:** `scripts/benchmark.sh`, which reads a folder of pages and scores them, with [how to gather the pages](OCR-BENCHMARK.md); and answers of Search that leave at whole quarters of a second.

**Tests:** `tests/benchmark.rs`, `tests/search_page.rs`, `tests/search.rs`. **Feeds:** W8.6 (Gate B).

---

### Stage 5 — Activity log and integrity

Goal: a tamper-evident log and fixity checks. The log writer itself was built in W2.4. **Ends with:** the chain, digest and fixity checks run and alert on failure.

#### W5.1 — Hash chain

**Status:** Done 2026-12-22 (D-161), built before Stage 3 · **Features:** F5.7 · **Decisions:** D-061, D-161 · **Depends on:** W2.4

**Objective:** Any change to past log entries can be detected.

**Scope:** one chain per company; each entry stores the hash of the previous one; personal details sit in a redactable payload so erasure (W11.4) doesn't break the chain.

**Acceptance criteria**
- [x] Changing one old entry directly in the database makes verification fail at that entry. Tests: `a_change_to_any_field_breaks_the_chain_at_that_entry`.
- [x] Redacting a payload keeps the chain verifiable. Tests: `an_erased_payload_keeps_the_chain`.
- [x] Two companies' chains are independent. Tests: `two_companies_chains_are_apart`.

**Tests:** database tests; verification tests.

#### W5.2 — Log digest and nightly verification

**Status:** Partly done, 2026-12-27: built and tested on the stand-in for S3; the lock on real storage waits for an AWS account (CT-08, D-187) · **Features:** F5.8 · **Decisions:** D-061, D-197 · **Depends on:** W5.1, W3.1

**Objective:** A daily fingerprint of each company's log is kept where we can't change it.

**Scope:** a daily digest written to locked (object-lock) storage; nightly verification of each chain against its digests; an alert on any mismatch.

**Acceptance criteria**
- [ ] A digest object can't be deleted or overwritten during its lock period (tested on real storage). On the stand-in it holds (`nobody_removes_or_changes_a_digest`). **Waits for an AWS account.**
- [x] A broken chain raises an alert the next night (`a_rewritten_log_shows_against_its_digest`).

**Built:** `src/digests.rs`, and `activity:verify --keep`, which the scheduler runs every night: it checks each chain, compares it with every digest in the locked bucket, keeps today's and has us told of trouble.

**Tests:** `tests/digests.rs`, `tests/storage.rs` (what the key may do).

#### W5.3 — Fixity checks

**Status:** Done · **Features:** F5.9 · **Decisions:** D-031, D-061, D-196 · **Depends on:** W3.3

**Objective:** Prove stored files are still exactly what was uploaded.

**Scope:** re-hash on arrival, move and restore; a rolling 90-day pass over all Original files plus a nightly random sample; "Integrity last verified" on each Document; a written procedure for a mismatch.

**Acceptance criteria**
- [x] A file changed in storage is caught by the next check and raises an alert (`a_changed_file_is_found_and_never_given_out`, `a_missing_file_is_found`).
- [x] Every Original file is checked at least once in 90 days (`every_file_is_checked_within_90_days`, and the command `fixity:report`).
- [x] The Document page shows the last verification date (`a_changed_file_is_found_and_never_given_out`, and the `document` browser flow).

**Built:** `src/fixity.rs`, the job `storage.check` (`src/jobs/check_files.rs`) and the commands `fixity:check`, `fixity:watch` and `fixity:report`; what was found stays in `fixity_checks`; [the procedure for a mismatch](FIXITY-PROCEDURE.md).

**Tests:** `tests/fixity.rs`, which changes and removes files in storage itself; `tests/browser/document-flow.cjs`.

#### W5.4 — Activity page

**Status:** Done (built before Stage 3, by the owner's choice) · **Features:** F5.10 · **Decisions:** R20 7.11, D-056, D-060, D-162 · **Depends on:** W2.4, W2.9

**Objective:** Company admins see the company-wide log and can export it.

**Scope (D-162):** for admins only; filters by person, kind, Document or Folder, and dates; CSV export (logged, at most 50,000 rows); entries about Confidential folders the admin can't open are left out, under one line that is always there.

**Acceptance criteria**
- [x] An admin sees no entries for Confidential folders they aren't granted. Tests: `a_confidential_folder_leaves_no_trace_for_an_admin_outside_it`.
- [x] A View-only user sees no IP addresses or views on the page (moved from W2.4, D-147). Tests: `only_an_admin_has_the_page`.
- [x] The CSV export matches the filtered list and is itself logged. Tests: `the_file_holds_what_the_filters_find_and_is_logged`.
- [x] Times in the CSV state their zone (Asia/Manila, with the offset) (W1.12). Tests: `the_file_holds_what_the_filters_find_and_is_logged`.
- [x] An admin without `export` sees no export button and gets a 403 from the export route (moved from W1.8). Tests: `an_export_needs_the_ability_and_a_recent_password`.
- [x] The CSV export needs a recent password re-entry (W1.9, D-143). Tests: `an_export_needs_the_ability_and_a_recent_password`.

**Built:** `/activity` for admins, with the filters, "Everything about this", and pages of 50 (`src/activity_list.rs`); the CSV (`POST /activity/export`), whose entry is committed before the file is given. The words of every entry are now in one place (`src/activity_words.rs`), read by a Document's page, this page and the CSV. Migration 0037 names the people who acted, those who left included.

**Tests:** feature tests; leak test; `tests/browser/activity-flow.cjs`.

#### W5.5 — Security log copy and retention

**Status:** Done, 2026-12-27, on the stand-in for S3; the bucket on AWS comes with an account (CT-08, D-187) · **Features:** F5.11, F5.12 · **Decisions:** D-062, D-102, D-168, D-198 · **Depends on:** W1.10

**Objective:** The Security log survives even if the database is lost or tampered with, and every log is kept for the agreed time.

**Scope**
- Security log entries copied within about a minute to append-only storage outside the database, kept 2 years.
- Retention: Activity log for the account's life; Security log 2 years; app logs 30 days; digests 10 years.
- The Security log's write-once trigger lets the purge role delete rows older than 2 years and nothing newer (D-148); today it refuses every delete.

**Acceptance criteria**
- [x] A Security log entry appears in the outside store within 2 minutes (`every_row_is_copied_within_a_minute`, `a_long_backlog_goes_in_one_run`, and we are told when it does not: `what_cannot_be_copied_waits_and_is_told`).
- [x] Retention jobs remove only what is past its period (test with rows of every age: the period runs on the database's clock). Tests: `only_what_is_past_two_years_goes`, `nobody_can_shorten_the_period`.

**Built:** `security:forget-old`, every night at 02:20 in Manila, deletes Security log rows past 2 years; the period is in the database (migration 0042), whose trigger refuses anything newer. The daily log files keep 30 days (`LOG_DAILY_DAYS`). `security:copy`, every minute, copies new rows to storage outside the database (migration 0055), and a row is deleted here only once its copy is stored. The digests' 10 years are their bucket's lock (W5.2).

**Tests:** job tests; infrastructure check.

#### W5.6 — "Tamper-evident" claim gate

**Status:** Pending · **Features:** F5.13 · **Decisions:** D-029 · **Depends on:** W5.1, W5.2

**Objective:** We only say "tamper-evident for changes after upload" once it is true in production.

**Acceptance criteria**
- [ ] Chain and digest running in production for at least one full verification cycle (record).
- [ ] Owner signs off before the wording appears in the product or sales material.

**Tests:** written record.

---

### Stage 6 — Contacts, Projects and Links

Goal: Documents connected to clients and projects without copies. **Ends with:** a Document can be linked to several Contacts and Projects, and their pages show only what the viewer may open.

#### W6.1 — Contacts

**Status:** Done (built before Stage 3, by the owner's choice) · **Features:** F6.1 · **Decisions:** D-120, D-163 · **Depends on:** W1.2

**Objective:** The people and organisations a company deals with.

**Scope:** clients, suppliers, people and agencies: name, kind, TIN, address and contact persons; CSV import with a preview and error report.

**Acceptance criteria**
- [x] A CSV of 1,000 Contacts imports with row-level errors reported and nothing half-imported. Tests: `a_thousand_contacts_go_in_together_or_not_at_all`, `each_problem_names_its_row_and_column`.
- [x] TINs are validated and normalised (W4.5 format: digits only, the branch as 5 digits). The tax adviser confirms the format before the pilot (D-163). Tests: `one_tin_is_found_however_it_is_typed`, `a_contact_is_added_tidy_and_logged`.

**Built:** `/contacts` with search, kind and client or supplier filters and pages of 50, a page per Contact with its history, `/contacts/deleted` and `/contacts/import` (`src/contacts.rs`, `src/contact_import.rs`, `src/tin.rs`; migration 0038). The Activity page names the Contact an entry is about and has a kind "Contacts".

**Tests:** `tests/contacts.rs`, `tests/contact_import.rs`, the isolation sweep, `tests/activity_words.rs`; `tests/browser/contacts-flow.cjs`.

#### W6.2 — Projects

**Status:** Done (built before Stage 3, by the owner's choice) · **Features:** F6.2 · **Decisions:** D-120, D-164 · **Depends on:** W6.1

**Objective:** The work a company's Documents belong to.

**Scope:** name, code, Contact, status and dates. The word for Project is set by industry packs (Matter, Case, Job, Loan) later (W13.1).

**Acceptance criteria**
- [x] A Project belongs to at most one main Contact and can be filtered by status. Tests: `only_a_contact_of_the_company_can_be_chosen`, `the_list_finds_filters_and_pages`.
- [x] The display word can be changed per company without code changes. Tests: `a_company_has_its_own_word_for_projects`.

**Built:** `/projects` with search, a status filter that opens on those not closed, and pages of 50; a page per Project with its history; `/projects/deleted`; the word for Projects, chosen by an admin on that page and used on every page and in the Activity log; a Contact's Projects on its page; and `/contacts/find`, which gives Contacts to choose from by part of a name and which W6.3 can use (`src/projects.rs`, `src/forms.rs`; migration 0039). The Activity page names the Project an entry is about and has a kind for them, under the company's word.

**Tests:** `tests/projects.rs`, the isolation sweep, `tests/schema.rs`, `tests/log_markers.rs`, `tests/activity_words.rs`; `resources/js/lib/projects.test.ts`; `tests/browser/projects-flow.cjs`.

#### W6.3 — Labelled Links

**Status:** Done 2026-12-27 (D-179; its search filters came with W4.6) · **Features:** F6.3, F6.5, F6.6 · **Decisions:** D-019, D-069, D-120, D-179 · **Depends on:** W6.2, W3.7

**Objective:** One Document can belong to many Contacts and Projects without copies.

**Scope**
- Links with configurable types ("contract of", "receipt for").
- Choose Contacts and Projects in the Inbox filing panel and on the Document page.
- Deleting a Contact or Project keeps its Documents and Links; the Link is marked "deleted" and logged.
- Contact and Project filters added to search (W4.6).
- Company admins manage the link types (moved from W7.1, D-165).

**Acceptance criteria**
- [x] One Document linked to three Contacts is stored once. Test: `one_document_belongs_to_three_contacts_and_a_project_and_is_kept_once`.
- [x] Deleting a Project leaves its Documents in place, with the Link shown as deleted. Test: `deleting_a_contact_or_project_leaves_the_document_and_marks_the_link`.
- [x] Search can filter by Contact and Project (from W4.6). Test: `each_filter_narrows_the_results`.

**Built:** Links on the Document page and in the filing panel, up to 50 on a Document and 10 while filing; `/link-types`, where an admin adds, renames, retires and brings back the company's types, beside Document types; seven types to start with; and `/projects/find`, which gives Projects to choose from by part of a name or code (`src/links.rs`; migrations 0045 and 0047). `resources/js/components/record-picker.tsx` is the picker that Contacts and Projects share.

**Tests:** `tests/links.rs`, the isolation sweep, `tests/schema.rs`, `tests/log_markers.rs`, `tests/activity_words.rs`; `resources/js/lib/links.test.ts`; `tests/browser/links-flow.cjs`.

#### W6.4 — Contact and Project pages

**Status:** Done · **Features:** F6.4, F6.7, F6.8 · **Decisions:** D-056, D-093, D-113, D-120, D-180 · **Depends on:** W6.3, W2.9

**Objective:** See everything about a client or project in one place, but only what you may open.

**Scope**
- Every linked Document by type, with a timeline.
- A Documents panel with "attach": a file attached there is checked and filed directly, not through the Inbox.
- Every company user with `use` sees Contacts and Projects; the Documents panel shows only Documents the viewer may open.
- Company admins set a default Folder per Document type, used when attaching (D-113; moved from W7.1, D-165).

**Acceptance criteria**
- [x] The panel count equals the Documents the viewer can open. Test: `a_page_lists_and_counts_only_what_its_reader_can_open`.
- [x] A file attached on a Project page goes through the virus scan and is filed with the Link. (`an_attached_file_is_filed_directly_with_its_link`, `an_attached_file_with_a_virus_is_never_filed`)

**Built:** on each Contact's and Project's page, the Documents linked to it that the reader can open, newest first under each year, narrowed to one Document type, 50 to a page; "Attach a file", which asks for the file, its Document type, how it belongs and the Folder, and files it once it is checked; and on the Document types page, the Folder each type starts with there (`src/attaching.rs`; `links::documents`; migration 0046). A file that can no longer be filed where it was sent waits in its uploader's Inbox.

**Tests:** `tests/attaching.rs`, the isolation sweep, `tests/schema.rs`, `tests/activity_words.rs`; `resources/js/lib/record-documents.test.ts`; `tests/browser/attaching-flow.cjs`.

---

### Stage 7 — Admin, export, backup and operations → Gate A

Goal: everything needed to run our own company on Recordant. **Ends with:** Gate A (see §9).

#### W7.1 — Company settings and user admin

**Status:** Done (built before Stage 3, by the owner's choice) · **Features:** F7.1, F7.2 · **Decisions:** D-033, D-054, D-058, D-092, D-165 · **Depends on:** W1.8

**Objective:** Company admins run their own company.

**Scope**
- Settings: idle time. Link types to W6.3 and the default Folder per Document type to W6.4 (D-165). (Two-step sign-in is required for everyone, so there is no switch for it: D-144.)
- A member's two-step sign-in can be reset here, through `factors::reset_member` (W1.6): admins only, logged, password re-entry, and only for someone in no other company.
- Users: deactivate, roles, abilities, Inbox reviewers, on the People page that W1.4 starts with members and invitations (D-145).

**Acceptance criteria**
- [x] Each setting takes effect and is logged with old and new values. Tests: `an_admin_sets_how_long_people_may_be_idle`, `a_shorter_time_signs_out_someone_idle`.
- [x] A deactivated user is signed out at once. Tests: `someone_deactivated_is_out_everywhere_at_once`.
- [x] The role pages change roles only through `src/roles.rs` (admins only, logged, never the last admin; W1.8) and need password re-entry (W1.9). An admin can copy a preset role, rename it and change what it allows. Tests: `an_admin_adds_changes_and_deletes_a_role`, `a_company_keeps_at_least_one_admin`.

**Built:** on `/people`, "Manage" on a member's row: another role, a reset of their two-step sign-in, deactivate and reactivate (`src/members.rs`). `/roles`: what each role allows and who has it, adding one from an existing one, changing and deleting (`src/roles.rs`). `/company-settings`: the idle time and the company's record (`src/company_settings.rs`). When any of this lets a person into a Confidential folder, those who manage it are told by email (`src/confidential.rs`). Migration 0040 marks deactivated memberships and leaves them out of every lookup and of Folder access, and keeps the preset roles. Every query on `memberships` says what it does with deactivated people; Semgrep checks it.

**Tests:** `tests/members.rs`, `tests/roles.rs`, `tests/roles_page.rs`, `tests/company_settings.rs`, `tests/confidential_notices.rs`; the isolation sweep; `tests/browser/people-flow.cjs`.

#### W7.2 — Usage page

**Status:** Done 2026-12-27 (D-207) · **Features:** F7.3 · **Decisions:** D-097, D-207 · **Depends on:** W4.3, W3.1

**Objective:** Companies and our staff see storage and OCR use. No limits are enforced yet.

**Acceptance criteria**
- [x] Storage and OCR page numbers match the raw counts in a test company (`an_admin_sees_what_the_company_uses`, `our_staff_see_the_same_numbers`).

**Built:** `src/usage.rs`, `/usage` for a company's admins, and the pages read in the console's list of companies; storage counts a shared file once.

**Tests:** feature tests.

#### W7.3 — Company export and exit

**Status:** Done, 2026-12-27, on the stand-in for S3; the lawyer still reads the certificate and the periods (CT-02), and a rehearsal on real servers is W8.5 · **Features:** F7.4, F7.5 · **Decisions:** D-033, D-083, D-090, D-181, D-200 · **Depends on:** W6.3, W5.4

**Objective:** A company can take all its records and leave.

**Scope**
- Export of Original files, details, Versions, Links and the Activity log, in open formats with a manifest of hashes. Run by our staff at first.
- Exit: 30 days of read-only export; live deletion within 7 days after; a deletion certificate naming the last backup expiry.

**Acceptance criteria**
- [x] An export re-hashes to the stored hashes for every file. Tests: `every_file_is_there_as_it_was_accepted`, `what_is_missing_or_different_is_named_and_stops_nothing`.
- [x] Times in the export are ISO 8601 with their offset, and the manifest names the time zone (W1.12). Tests: `every_list_is_exact_and_holds_nothing_of_another_company`, `every_file_is_there_as_it_was_accepted`.
- [x] After exit, the company's rows and objects are gone from live systems within 7 days (checked). Tests: `all_of_it_goes_and_nothing_of_another_company`, `a_company_nobody_deleted_is_told`.
- [x] The certificate states the date the last backup holding the data expires. Test: `all_of_it_goes_and_nothing_of_another_company`.

**Built:** `company:export` (`src/console/company_export.rs`, `src/export.rs`), run on the worker for an admin of the company who asked: every Original file, every list as CSV and as JSON lines, a manifest with the size and SHA-256 of each file, and a `README.txt` that explains it, the Activity log's fingerprints included. It is in the company's Activity log and our Security log before the first file is written. How the folder reaches the client is settled with hosting (CT-08).

Leaving (D-200): our staff end the contract in the console, and until 30 days later the company's people read and download and change nothing, which the database refuses too; then `company:delete` (`src/leaving.rs`, `src/console/exit.rs`) deletes every row and every copy of every file, looks for what is left, and writes the certificate. `company:watch` tells us when that is late, and a restore does not bring the company back (W7.4). [EXIT-PROCEDURE.md](EXIT-PROCEDURE.md) has the steps.

**Tests:** `tests/company_export.rs`, `tests/leaving.rs`, `tests/browser/leaving-flow.cjs`.

#### W7.4 — Purge ledger, restore marker and delete categories

**Status:** Done, 2026-12-27, on the stand-in for S3; the bucket on AWS comes with an account (CT-08, D-187), and a drill with a real backup is W7.5 · **Features:** F7.6, F7.7 · **Decisions:** D-082, D-084, D-100, D-199 · **Depends on:** W2.10, W3.1

**Objective:** A restore from backup never brings back data that was meant to be gone.

**Scope**
- Every permanent deletion recorded in a ledger outside the database and replayed after any restore.
- A marker records any lost log period after a restore.
- Delete categories: clean-up/mistake, disposal, data-subject erasure; only the first can be recovered from backup.

**Acceptance criteria**
- [x] In a restore test, a Document erased after the backup is erased again by the ledger replay (`what_was_erased_after_the_backup_is_erased_again`).
- [x] A restore writes a marker showing the gap in the log (`the_log_shows_the_gap`).

**Built:** `src/ledger.rs` and `ledger:copy`, every minute; `restore:finish`, which deletes again what a restore brought back and marks the gap; [RESTORE-PROCEDURE.md](RESTORE-PROCEDURE.md), what we do around it. Bringing back one company's clean-up from a backup (D-082) needs backups, so it comes with W7.5.

**Tests:** `tests/restore.rs`, with a part of the database's work rolled back while the storage keeps what it was given; the drill on staging is W7.5's.

#### W7.5 — Backups and restore checks

**Status:** Partly done 2026-12-30 (D-255); waits for the AWS accounts (D-187) · **Features:** F7.8, F7.9 · **Decisions:** D-079–D-081, D-085, D-255 · **Depends on:** W7.4, W7.7

**Objective:** Data can be brought back after any accident.

**Scope**
- 35-day point-in-time restore for the database; Original-file versioning (W3.1); daily locked backups in a second region; monthly copies kept 120 days.
- Restore runbook; an automatic restore check every month. The runbook runs `ANALYZE` after every restore: without it, queries on a large company are planned blind (found by Q5's restore check, D-174).

**Acceptance criteria**
- [ ] A point-in-time restore to a chosen minute succeeds on staging.
- [ ] The monthly restore check runs and reports success or failure.
- [ ] The runbook is written and someone other than its writer has followed it.

**Tests:** restore test; written record.

**Built:** the copies themselves came with W7.7 (`infrastructure/site/backup.tf`). `restore:check` looks at a restored database (`src/restore_checks.rs`; `tests/restore_checks.rs`): how old it is, whether it keeps companies apart, whether every company is there, and whether each Activity log holds up to the last fingerprint kept outside on the day before. `scripts/large-database.sh` runs it on a real copy of 100,000 Documents. Each month AWS restores the newest copies, and the web server looks at the database and at a sample of the files, tells AWS and tells us (`infrastructure/server/restore-check.py`, tried by `scripts/restore-check-try.py`). [RESTORE-PROCEDURE.md](RESTORE-PROCEDURE.md) says how to make a restored database, too.

**Still open:** all three boxes need the account: a restore on staging, a first monthly check of AWS's own, and someone who follows the runbook there. Then the first quarterly drill (D-085).

#### W7.6 — Alerts and on-call

**Status:** Partly done 2026-12-27 (D-208); waits for the people (CT-09) and the servers (W7.7) · **Features:** F7.10, F7.11 · **Decisions:** D-087, D-208 · **Depends on:** W3.3, W5.2, CT-09

**Objective:** Problems reach a named person quickly.

**Scope:** alerts for scanner down, stale signatures, queues, fixity, chain and digest failures, disk, clock drift and backup health; a named on-call person and a named backup; a break-glass kit.

**Acceptance criteria**
- [ ] Each alert fires in a test and reaches the on-call person.
- [ ] The break-glass kit is written, stored safely and checked.

**Built:** every alert fires in a test, backup health among them since W7.5 (D-255), is told again every day while it lasts, and goes to each address in `ALERTS_TO` (`src/alerts.rs`, `src/servers.rs`; `we_are_told_of_servers_and_queues_in_trouble`, `emails_that_wait_are_told_without_the_queue`, `what_lasts_is_told_again_every_day`). `/health` answers a monitor outside. [ON-CALL.md](ON-CALL.md) has what to do and what goes in the kit.

**Still open:** the first box needs the person on call and a test that reaches them (`alerts:try`); the second needs the accounts and keys that the kit is to hold.

**Tests:** alert tests; written record.

#### W7.7 — Infrastructure as code and hosting

**Status:** Partly done 2026-12-27 (D-209); waits for the AWS accounts (D-187) · **Features:** F7.12, F7.13 · **Decisions:** D-125, D-187, D-209, R20 9.12 · **Depends on:** CT-08

**Objective:** The production environment can be rebuilt from code, on hosting that meets D-125.

**Acceptance criteria**
- [ ] The whole environment is created from code in the second region in a test.
- [ ] A written check shows the hosting meets each requirement in D-125.

**Built:** everything on AWS as code, with the script that operates it and a server's own set-up ([infrastructure/README.md](../../infrastructure/README.md)). Checked without AWS on every change: `scripts/check-infrastructure.sh` applies it to a stand-in, for staging and for production, and asks what it made, with each requirement of D-125 by name; `scripts/infrastructure-server.sh` lets a new machine become each server.

**Still open:** both boxes. A stand-in shows that the code says what we decided, not that AWS does it. The first is a rebuild of staging in another region; the second is the same questions, asked of AWS itself, with a restore from the locked copy (W7.5).

**Tests:** rebuild test; written record.

#### W7.8 — Gate A review

**Status:** Pending · **Features:** F7.14 · **Decisions:** D-017, D-052, D-091, D-127 · **Depends on:** W7.1–W7.7, all of Stages 1–6

**Objective:** Confirm everything on the Gate A checklist (§9) before our own company starts using Recordant.

**Scope:** the manual two-company check (D-091): two people, two companies, trying to see each other's data through every screen; then the Gate A checklist.

**Acceptance criteria**
- [ ] Manual two-company check done and recorded with no findings open.
- [ ] Every Gate A item in §9 checked, with evidence.
- [ ] Owner signs Gate A (PD-05).

**Tests:** manual check record; isolation suite green.

---

### Stage 8 — First-client readiness → Gate B

Goal: everything needed before a client outside our company stores records with us. **Ends with:** Gate B (see §9).

#### W8.1 — Integrity checks in production

**Status:** Pending · **Features:** F8.1 · **Decisions:** D-061 · **Depends on:** W5.1–W5.3, W7.8

**Acceptance criteria**
- [ ] Chain, digest, nightly verification and fixity checks run in production for at least two weeks without an unexplained failure.

**Tests:** production job reports.

#### W8.2 — Locked backups and the first restore drill

**Status:** Pending · **Features:** F8.2 · **Decisions:** D-080, D-085 · **Depends on:** W7.5

**Acceptance criteria**
- [ ] Locked backups in the second region are running.
- [ ] A full restore drill is done and written up: time taken, problems found, fixes made.

**Tests:** drill record.

#### W8.3 — MFA enforced for admins

**Status:** Partly done (the first box waits for production) · **Features:** F8.3 · **Decisions:** D-058, D-144, D-169 · **Depends on:** W1.6

**Acceptance criteria**
- [ ] No admin account in production lacks MFA (query).
- [x] An admin can't turn off their own MFA. Tests: `the_last_way_in_stays`.

**Built:** everyone sets up a second step at their first sign-in, and nobody can remove their last one (W1.6). `mfa:check` lists every admin and staff account without one, and ends with an error if there is any; it is run in production before the pilot.

**Tests:** `tests/mfa_check.rs`; `tests/account_passkeys.rs` for the last way in; the production check.

#### W8.4 — Interim support policy

**Status:** Pending · **Features:** F8.4 · **Decisions:** D-095 · **Depends on:** W7.8

**Objective:** Until support access (W9.1) exists, our staff never see client content; help is given by screen-share with the client's admin.

**Acceptance criteria**
- [ ] Policy written, agreed by the owner, and given to the first client.

**Tests:** written record.

#### W8.5 — Exit runbook tested

**Status:** Pending · **Features:** F8.5 · **Decisions:** D-083 · **Depends on:** W7.3, W7.4

**Acceptance criteria**
- [ ] The exit runbook is run on a copy of our own company, from export to certificate, and the result is recorded.

**Tests:** written record.

#### W8.6 — Benchmark, search test and pilot report

**Status:** Pending · **Features:** F8.6, F8.7 · **Decisions:** D-017, D-050, D-068 · **Depends on:** W4.8, W7.8

**Acceptance criteria**
- [ ] OCR benchmark passes the owner's bar; search and leak tests pass (W4.8).
- [ ] Pilot report written: usage, event volume, operations hours, OCR backlog, Inbox age.

**Tests:** benchmark results; pilot report.

#### W8.7 — Gate B review and company privacy tasks

**Status:** Pending · **Features:** F8.8 · **Decisions:** D-029, D-032, D-109, D-118, D-126, D-127 · **Depends on:** W8.1–W8.6, W8.8, CT-01, CT-06, CT-07, CT-11, CT-12

**Objective:** Confirm everything on the Gate B checklist (§9) before the first external client.

**Scope:** NPC registration and a named DPO; a data processing addendum with 24-hour breach notice; a sub-processor list; an incident procedure; lawyer review of the claims list; brand and domain cleared; first client chosen with free-pilot terms in writing.

**Acceptance criteria**
- [ ] Every Gate B item in §9 checked, with evidence.
- [ ] Owner signs Gate B (PD-05).

**Tests:** written record.

#### W8.8 — Guide for the people who use Recordant

**Status:** In progress, before its stage ([issue 90](https://github.com/Enriquez-Johnmark/recordant/issues/90)): people read it at `/guide`; all its parts are written; the lawyer’s reading and a trial with someone new are still to come · **Features:** F8.9 · **Decisions:** D-029, D-260 · **Depends on:** W2.13, W3.7

**Objective:** Someone who never saw Recordant can do each everyday task alone, with one short page for each task.

**Scope,** in this order: (1) first steps for an admin: company, people, roles, Folders, Document types; (2) daily work: sending files, filing, finding, new Versions, scanning; (3) approval, Official, expiry dates, reminders, reports; (4) sharing with people outside: share links, the client portal, upload links; (5) for admins: legal hold, retention, disposal, personal data, export; (6) short answers to “why can’t I see this?” and “what do I do when…?”. The texts are in `docs/guide/`, and people read them inside Recordant (D-260). Not in it: changes to screens, the API reference, our own procedures, legal advice.

**Acceptance criteria**
- [ ] Each task above has a page of its own: what you want, the steps, what you should see, who can do it, and what is off by default.
- [ ] Every step was done in the running app with made-up data before it was written, and the record says at which commit (`docs/guide/TRIED.md`).
- [x] Every button, menu item and page the guide names is one the app has; a check fails when one is renamed. (`resources/js/lib/guide-words.test.ts`. It looks at every screen together: a word that another screen still has is not missed. It holds the sentences the guide quotes too.)
- [x] The guide opens from the menu of every page that has one, and without signing in, on a desktop and a phone, with the keyboard alone and without accessibility findings. (`tests/browser/guide-flow.cjs`)
- [x] It says nothing about any company. (`tests/guide.rs`)
- [ ] Text that touches the law is marked, and the lawyer has read it before a client does.
- [ ] Someone who does not know Recordant has done five tasks with the guide alone, and what stopped them was mended.

**Tests:** the check of the guide's words; a browser flow; a trial with someone who does not know Recordant.

---
## 8. Work items, Stages 9–16 (the rest of the product)

Items in these stages are confirmed in more detail when their stage starts. Features marked **New** in FEATURES.md are a recommendation until then.

### Stage 9 — Support access and conveniences → Second-client gate

Goal: what the second client needs. **Ends with:** the second-client gate (see §9).

#### W9.1 — Support access workflow

**Status:** Done, before its stage; turned off until the contract allows it (D-095) · **Features:** F9.1 · **Decisions:** D-057, D-109, D-234 · **Depends on:** W8.7

**Objective:** Our staff can help inside a client's company only with the client's approval, read-only and time-limited.

**Scope**
- Request → client admin approves with MFA → read-only access, 4 hours by default, revoked automatically, shown in the client's Activity log.
- Break-glass access needs two of our approvers and tells the client within 24 hours.

**Acceptance criteria**
- [x] Without an approved request, a staff account gets 404 on every company route (`our_staff_reach_nothing_of_a_company`, over every route of the isolation sweep).
- [x] Access ends on time without anyone acting (`it_ends_by_itself_and_an_admin_ends_it_sooner`).
- [x] Every page a staff member opens during access is in the client's log (`every_page_they_open_is_in_the_companys_log`).
- [x] Break-glass with one approver is refused; with two it works and the client notice is sent (`an_emergency_takes_two_of_us_and_tells_every_admin`).
- [x] Approving a request needs a recent password re-entry as well as MFA (W1.9, D-143) (`an_admin_lets_our_staff_in_to_the_folders_they_choose`; the second step is part of every sign-in, D-144).

**Before it is turned on:** the lawyer words it in the data processing addendum (CT-04), the clients are told, and then `SUPPORT_ACCESS=true` on the web server (`"support_access": true` in our AWS settings).

**Tests:** `tests/support_access.rs`, `tests/isolation.rs`, `tests/activity_words.rs`, `resources/js/lib/support-access.test.ts`, `tests/browser/support-flow.cjs`.

#### W9.2 — Stale-draft warning and related documents

**Status:** Done (built before Stage 3, by the owner's choice) · **Features:** F9.2, F9.3 · **Decisions:** D-039, D-040, D-090, D-166 · **Depends on:** W2.2

**Scope:** "Based on v1, but v2 is now official" on a stale Draft; Related documents with labelled relations ("amends", "replaces", "attachment of"), shown on both Documents.

**Acceptance criteria**
- [x] A Draft based on a Superseded Version shows the warning. Tests: `a_draft_says_when_the_official_changed`.
- [x] An amendment linked with "amends" appears on the original's page, only for viewers who can open it. Tests: `each_document_shows_the_other_from_its_own_side`, `nobody_learns_of_a_document_they_cannot_open`.

**Built:** on the Document page, a "Related documents" panel with a form that finds the other Document by title or reference (`src/relations.rs`, migration 0041); each change is an entry on both Documents, and only someone who can open both sees the relation or the entries. A Draft whose base is no longer the Official says so on its row and where it is marked Official (`out_of_date` in `src/versions.rs`).

**Tests:** `tests/related_documents.rs`, with the leak test; `tests/document_page.rs` for the Draft; the isolation sweep; `tests/browser/related-flow.cjs`.

#### W9.3 — Include history and Search Trash

**Status:** Done 2026-12-27 (D-210) · **Features:** F9.4 · **Decisions:** D-065, D-090, D-210 · **Depends on:** W4.4, W2.10

**Scope:** an "include history" switch that adds Superseded and Withdrawn text to results; Trash search for Manage holders.

**Acceptance criteria**
- [x] Withdrawn text is found only with the switch on. Tests: `older_versions_are_found_only_when_asked_for`, `older_versions_are_for_those_who_contribute`.
- [x] Trash search is refused for users without Manage. Test: `it_is_refused_without_manage`.

**Built:** "Include older Versions" on the Search page, for whoever contributes to a Folder, and a search box on the Trash page, for whoever manages one (`history` and `find_in_trash` in `src/search.rs`, `trash::search`). No migration.

**Tests:** `tests/search.rs`, `tests/search_page.rs`, `tests/trash_search.rs`; `tests/browser/search-flow.cjs` and `tests/browser/trash-flow.cjs`.

#### W9.4 — Taglish synonyms and the OCR-quality flag

**Status:** Done 2026-12-27 (D-211) · **Features:** F9.5, F9.6 · **Decisions:** D-090, D-211 · **Depends on:** W4.4, W4.2

**Scope:** a synonym list (*resibo* → receipt, and similar), maintained as setup data; "OCR quality low" flag from page confidence, with a prompt to rescan.

**Acceptance criteria**
- [x] "resibo" finds a Document that says "receipt". Test: `a_word_finds_what_says_it_in_the_other_language`.
- [x] A page below the confidence threshold shows the flag. Tests: `a_page_that_was_hard_to_read_is_told`, `a_file_that_was_hard_to_read_says_so`.

**Built:** the list of words (`src/search/meanings.rs`), "Did you mean" for typing mistakes, which W4.4 left to this item (`src/search/nearest.rs`), and "Hard to read" on the Document page and in the Inbox (`reading::how_read`). Migrations 0065 and 0066.

**Tests:** `tests/search.rs`, `tests/reading.rs`, `tests/reading_queue.rs`; `tests/browser/search-flow.cjs`.

#### W9.5 — Searchable PDF/A copy

**Status:** Done 2026-12-27 (D-213) · **Features:** F9.7 · **Decisions:** D-049, D-090, D-159, D-213 · **Depends on:** W4.1

**Scope:** a searchable PDF/A Derived copy of an unsigned scan or a photo, made on the worker when someone who may download the Version asks for it on the Document page; signed PDFs are skipped (W2.11).

**Acceptance criteria**
- [x] The copy passes a PDF/A validator (for example veraPDF). Tests: `it_is_pdf_a_and_its_words_are_found`, `a_scan_gets_a_searchable_copy_as_pdf_a`, `photos_get_one_too`.
- [x] No copy is made for a signed PDF. Test: `no_copy_is_made_of_a_signed_pdf`.

**Built:** `src/pdfa.rs` (the file), `src/searchable.rs` (asking, making and keeping one), `src/jobs/make_searchable.rs`, where each word stands from `containers/reader/` and `src/reading.rs`, the bucket for Derived files with a key for each side, and `resources/js/components/searchable-copy.tsx`. Migration 0068.

**Tests:** `tests/searchable_copies.rs`, `tests/pdfa.rs`, `tests/storage.rs`, `tests/leaving.rs`; `tests/browser/searchable-copy-flow.cjs`.

#### W9.6 — Self-service export

**Status:** Done 2026-12-27 (D-212) · **Features:** F9.8 · **Decisions:** D-090, D-181, D-212 · **Depends on:** W7.3

**Scope:** the Export page, second tab of Company settings: an admin whose role exports asks for every record of the company and fetches it as one ZIP file.

**Acceptance criteria**
- [x] A company admin with `export` runs a full export without our staff, with password re-entry; it is logged. Tests: `asking_is_logged_and_told_to_the_others`, `the_file_holds_every_record_and_checks_out`, `only_whoever_asked_can_fetch_it_for_seven_days`.
- [x] Without `export`, or without `admin`, the export cannot be started: 403 (moved from W1.8). Test: `only_an_admin_who_may_export_does`.

**Built:** `src/exports.rs`, `src/zip.rs`, the queue `export` on the web server, a key for each side of the exports bucket, and two emails. Migration 0067.

**Tests:** `tests/company_export_page.rs`, `tests/zip.rs`, `tests/storage.rs`, `tests/leaving.rs`; `tests/browser/export-flow.cjs`.

#### W9.7 — Range filters

**Status:** Done 2026-12-22 (D-183), built before Stage 3 · **Features:** F9.10; F9.9 is dropped (D-184) · **Decisions:** D-071, D-183, D-184 · **Depends on:** W6.3, W2.5

**Scope:** number, amount and date range filters on type-specific details. A Link type that gives View was the other half of this item; the owner decided that only Folders give access (D-184).

**Acceptance criteria**
- [x] Range filters work on custom number and date fields, and on amounts. Tests: `a_list_is_filtered_by_type_and_the_values_of_its_field`, `the_address_sets_the_filters_the_order_and_the_page`.

**Tests:** feature tests; the Folder list browser flow.

#### W9.8 — Quarterly drill and second-client gate review

**Status:** Pending · **Features:** F9.11 · **Decisions:** D-085, D-109 · **Depends on:** W9.1, W8.2

**Acceptance criteria**
- [ ] Second restore drill done and recorded.
- [ ] Every second-client gate item in §9 checked, with evidence; owner signs.

**Tests:** drill record; written record.

---

### Stage 10 — Workflow

Goal: approvals, reminders, document requests and scan-to-email.

#### W10.1 — Approval chains

**Status:** Done, before its stage · **Features:** F10.1 · **Decisions:** D-014, D-037, D-233 · **Depends on:** W2.2, W9.8

**Scope:** approval steps per Document type before "mark official"; formal rejection with a reason; urgent bypass by a Manage holder with a reason; all logged.

**Acceptance criteria**
- [x] A Document type with a two-step chain can't become Official until both steps approve (`it_is_official_only_once_both_steps_approved_it`; the database refuses it too, `the_database_holds_to_the_steps`).
- [x] A bypass needs a reason and is flagged in the log (`a_manager_can_go_without_approval_with_a_reason`), and on the Version.

**Tests:** `tests/approvals.rs`, `tests/isolation.rs`, `tests/activity_words.rs`, `tests/browser/approvals-flow.cjs`; the Requests page in `scripts/large/pages.cjs` and a race in `scripts/large/at-once.cjs`.

#### W10.2 — Reminders

**Status:** Done, before its stage · **Features:** F10.2 · **Decisions:** D-014, D-021, D-229 · **Depends on:** W2.6, W10.5

**Scope:** review dates and expiry reminders (permits, contracts, licences) by email and in the app, with lead times per Document type.

**Acceptance criteria**
- [x] A permit expiring in 30 days produces a reminder on the set day (time-travel test). *`a_permit_that_expires_in_30_days_is_reminded_of_on_the_day` in `tests/reminders.rs`, by the command that runs every morning.*
- [x] Reminders name only Documents the recipient may open. *`only_what_someone_can_open_is_named_to_them`; an email names none.*

**Tests:** job tests; leak test.

#### W10.3 — Document requests and the missing-documents checklist

**Status:** Done, before its stage · **Features:** F10.3, F10.4 · **Decisions:** D-022, D-120, D-231 · **Depends on:** W6.4, W10.5

**Scope:** a request placeholder with an assignee, due date and reminders, fulfilled by an upload; a checklist per Contact or Project from a list of required Document types.

**Acceptance criteria**
- [x] An upload against a request fills it and notifies the requester. `tests/requests.rs`
- [x] The checklist shows which required types are missing for a Project. `tests/checklists.rs`

**Tests:** feature tests.

#### W10.4 — Scan-to-email

**Status:** Partly done 2026-12-30, before its stage (D-256); waits for the AWS account and for a copier at a client · **Features:** F10.5 · **Decisions:** D-015, D-094, D-256 · **Depends on:** W3.3, CT-13

**Scope:** a per-company address; approved senders only; DMARC failures held; 40 MB per message at the mail service; attachments go through the full pipeline to the Inbox.

**Built:** the address, the approved senders and the held emails on the page Scan to email of the Company settings; what the scan worker does with each email; the bucket, its key and the rules of the mail service in `infrastructure/site/`, tried on the stand-in. It is off until a domain for it is set.

**Acceptance criteria**
- [x] Mail from an unapproved sender is held and never reaches the Inbox: `what_is_not_known_waits_for_an_admin`, also when it says that it is from an approved one and nothing proves it; the database refuses it too (`the_database_lets_nothing_in_by_another_way`).
- [ ] The mail service's own words are read as they are on the real account: an approved sender's email is taken, and one that only says so is held. *Waits for the AWS account (W7.7). Until it is known by which name the service signs, everything is held.*
- [ ] A copier at the client sends a scan that arrives in the Inbox (copier check, CT-13).

**Tests:** `tests/scan_mail.rs`, those of `src/scan_mail/message.rs`, the fuzz target `scan_mail`; `tests/isolation.rs`, `tests/production_check.rs`, `tests/storage.rs`, `tests/leaving.rs`, `tests/personal_data.rs` and `tests/company_export.rs` for what they do with one; `tests/browser/scan-to-email-flow.cjs`; a race in `scripts/large/at-once.cjs`; a field test record.

#### W10.5 — Notifications

**Status:** Done, before its stage · **Features:** F10.6 · **Decisions:** D-056, D-228 · **Depends on:** W9.8

**Scope:** an in-app notification centre and email digests; per-user settings; no notification names a Document the recipient can't open.

**Acceptance criteria**
- [x] Losing access to a Folder removes its notifications from the centre. *`losing_access_to_a_folder_takes_its_notifications_away` in `tests/notifications.rs`.*
- [x] Users can choose immediate, daily or no email. *`each_person_chooses_when_to_have_them_by_email`.*

**Tests:** feature tests; leak test.

#### W10.6 — Comments and mentions

**Status:** Done, before its stage · **Features:** F10.7 · **Decisions:** D-230 · **Depends on:** W10.5

**Scope:** comments on a Document with @mentions; logged; an @mention of someone without access doesn't grant access and tells the writer.

**Acceptance criteria**
- [x] Mentioning a user without access sends nothing to them and warns the writer. `tests/comments.rs`
- [x] Comments are kept with the Document in exports. `tests/comments.rs`, `tests/company_export.rs`

**Tests:** feature tests.

#### W10.7 — Reports

**Status:** Done, before its stage · **Features:** F10.8 · **Decisions:** D-143, D-232 · **Depends on:** W10.3

**Scope:** Documents per type, expiring soon, Inbox age, missing documents; CSV export.

**Acceptance criteria**
- [x] Each report counts only Documents the viewer may open (`documents_are_counted_by_type_for_whoever_looks`, `what_expires_is_listed_nearest_first`, `a_checklist_that_is_not_complete_is_listed`).
- [x] Report CSVs state the time zone of their times (W1.12) (`a_csv_needs_export_and_the_password_and_is_logged`).
- [x] A user without `export` can view reports but not download their CSVs: 403 (moved from W1.8; `a_csv_needs_export_and_the_password_and_is_logged`).
- [x] Downloading a report's CSV needs a recent password re-entry (W1.9, D-143; `a_csv_needs_export_and_the_password_and_is_logged`).

**Tests:** `tests/reports.rs`, `tests/isolation.rs`, `tests/activity_words.rs`, `resources/js/lib/reports.test.ts`, `tests/browser/reports-flow.cjs`; the pages in `scripts/large/pages.cjs`.

---

### Stage 11 — Records management and evidence

Goal: retention, legal hold, disposal and evidence. Starts only after the lawyer and tax adviser answer the retention questions (CT-03, CT-04).

#### W11.1 — Retention rules and schedules

**Status:** In progress (cloud-1, issue #71): the mechanism is built, before its stage; periods of our own wait for the tax adviser and the lawyer (CT-03, CT-04) · **Features:** F11.1, F11.8 · **Decisions:** D-014, D-027, D-117, D-236 · **Depends on:** W9.8, CT-03, CT-04

**Scope:** retention per Document type with a trigger (document date, event date, Project close), a review date and disposal approval; schedules per industry pack, including the National Archives' disposition schedules for government.

**Acceptance criteria**
- [x] A Document past its retention period appears in a disposal review list; nothing is deleted automatically (D-041) (`a_document_is_past_its_retention_from_the_day_after`, `a_project_counts_from_the_day_the_last_one_closed`, `the_list_is_of_what_the_admin_manages`).
- [ ] Each preset retention period cites its source (law, regulation or adviser answer). There is none yet: every type starts without a rule and the page says so. A company's own rule cannot be saved without its source (`an_admin_says_how_long_a_type_is_kept`).

**Left for later:** our own periods with their sources; schedules per industry pack, the National Archives' included (Stage 13). Disposal approved by a second admin is W11.3.

**Tests:** `tests/retention.rs`, `tests/isolation.rs`, `tests/leaving.rs`, `tests/company_export.rs`, `tests/activity_words.rs`, `resources/js/lib/retention.test.ts`, `tests/browser/retention-flow.cjs`, a race and three pages in `scripts/large-database.sh`.

#### W11.2 — Legal hold

**Status:** Done (cloud-1), before its stage and without waiting for W11.1: a hold needs no retention period · **Features:** F11.2 · **Decisions:** D-033, D-073, D-235 · **Depends on:** W11.1

**Scope:** holds on Documents, Folders, Contacts or Projects; a hold blocks deletion and disposal; S3's legal hold on held Original files, in place of the governance mode D-073 named.

**Acceptance criteria**
- [x] Deleting a held Document is refused, including by an admin (`nobody_deletes_what_is_on_hold`, `the_database_keeps_a_hold_in_order`).
- [x] The held Original file can't be deleted in storage during the hold, tested (`a_held_file_cannot_be_deleted_in_storage`).

**Left for later:** W11.1's retention and W11.3's disposal ask `is_held` before anything is due. Whether an erasure someone has a right to must win over a hold is the lawyer's to say (CT-04). On AWS the bucket is made with object lock from the start.

**Tests:** `tests/legal_holds.rs`, `tests/storage.rs`, `tests/leaving.rs`, `tests/activity_words.rs`, `resources/js/lib/holds.test.ts`, `tests/browser/legal-holds-flow.cjs`, two races and a page in `scripts/large-database.sh`.

#### W11.3 — Disposal log and certified deletion

**Status:** Done (2026-12-29, cloud-1), before its stage (D-237); the lawyer reads the certificate's words before the first client (CT-04) · **Features:** F11.3 · **Decisions:** D-033, D-041, D-237 · **Depends on:** W11.1, W7.4

**Scope:** a record of what was destroyed, when and by whose approval; a disposal certificate; ledger entries so a restore doesn't bring it back.

**Acceptance criteria**
- [x] A disposal produces a certificate listing Documents, approvers and dates (`one_admin_prepares_and_another_approves`, `an_admin_alone_is_said_to_be_alone`).
- [x] A restore test does not bring disposed files back (`what_was_disposed_of_is_not_brought_back`).

**Built:** `src/disposals.rs`, the page "Disposals" beside Trash, and choosing on the Retention list; migration `0097`. One admin prepares, another approves with the password; what may no longer go is taken out then and stays.

**Left for later:** an email to whoever can approve; more than two approvals; the lawyer's reading of the certificate (CT-04).

**Tests:** `tests/disposals.rs`, `tests/restore.rs`, `tests/isolation.rs`, `tests/leaving.rs`, `tests/company_export.rs`, `resources/js/lib/disposals.test.ts`, `tests/browser/disposals-flow.cjs`, a race and three pages in `scripts/large-database.sh`.

#### W11.4 — Data-subject tools

**Status:** Done 2026-12-27, before its stage (D-215) · **Features:** F11.4 · **Decisions:** D-033, D-061, D-215 · **Depends on:** W4.4, W5.1

**Scope:** search and an access report for one person; erasure with log-payload redaction that keeps the chain valid.

**Acceptance criteria**
- [x] An access report lists every Document and log entry naming the person, within the admin's access. Test: `it_finds_every_place_that_names_them_and_no_other`.
- [x] After erasure, the chain still verifies and the person's details are gone from payloads. Tests: `erased_details_are_gone_and_the_chain_verifies`, `an_erased_contact_is_nobody`.

**Built:** `src/personal_data.rs`, the page "Personal data" under Company settings, and "Erase" on Deleted Contacts; migration `0069`. An erasure goes in the ledger of permanent deletes, so a restore from backup brings nobody back.

**Left to the lawyer:** what a company may refuse to give or erase, and what it must keep. The page says to ask, and decides nothing.

**Tests:** `tests/personal_data.rs`; `a_person_erased_after_the_backup_is_erased_again` in `tests/restore.rs`; `resources/js/lib/personal-data.test.ts`; `tests/browser/personal-data-flow.cjs`.

#### W11.5 — Evidence pack

**Status:** In progress: built 2026-12-27 before its stage (D-214); what is open waits for the lawyer (CT-04) · **Features:** F11.5 · **Decisions:** D-029, D-031, D-214 · **Depends on:** W5.3, W5.4

**Scope:** one download with the Original file, its hash, the activity extract, fixity history and a draft custodian affidavit; no "court-admissible" wording.

**Acceptance criteria**
- [x] The hash in the pack matches the file in the pack. Tests: `it_holds_the_file_and_what_is_known_of_it`, `a_file_that_is_not_what_was_stored_has_no_pack`.
- [ ] The affidavit draft has been reviewed by the lawyer (CT-04). They read `src/evidence/`: the draft, what the pack says of itself, and how Recordant keeps files.

**Built:** `src/evidence.rs` with its words in `src/evidence/`, the button "Evidence pack" on a Version for whoever manages its Folder, and an entry in the Activity log for each pack. No migration.

**Tests:** `tests/evidence.rs`; `tests/browser/evidence-flow.cjs`; written record by the lawyer.

#### W11.6 — Time-stamps on the Log digest

**Status:** Done 2026-12-28, before its stage (D-226) · **Features:** F11.6 · **Decisions:** D-061, D-226, OQ-027 · **Depends on:** W5.2, RS-09

**Scope:** RFC 3161 time-stamps on each daily digest; PNPKI if DICT's service is live; a weekly digest email to the company admin.

**Acceptance criteria**
- [x] Each digest has a time-stamp token that verifies with standard tools (for example `openssl ts -verify`) (`each_digest_has_a_time_stamp`; tried with FreeTSA itself on 2026-12-28).

**Built:** `src/stamps.rs` asks the authority named in `TIMESTAMP_URL`, and `activity:verify --keep` keeps its answer beside each digest. The first digest of a week goes to the company's admins by email, which an admin can turn off on the Company settings page. We are told when a digest gets no time-stamp. How to check one is in [ON-CALL.md](ON-CALL.md).

**Still open, and no box:** whether PNPKI's service is live (OQ-027). It would be another address in that setting.

**Tests:** `tests/digests.rs`, `src/stamps.rs`, the `people` browser flow, the fuzz target `stamp`.

#### W11.7 — Database audit logging

**Status:** Partly done 2026-12-28, before its stage (D-223); waits for the AWS accounts (D-187) · **Features:** F11.7 · **Decisions:** D-061, D-121, D-223 · **Depends on:** W7.7

**Scope:** PostgreSQL audit logging for role changes, schema changes and direct sessions, sent to the outside store.

**Acceptance criteria**
- [ ] A manual change by a database administrator appears in the audit log.

**Built:** the settings and roles that write down whatever is done by hand, AWS's log that keeps it for two years, and an email when someone signs in ([infrastructure/README.md](../../infrastructure/README.md)). `scripts/database-audit.sh` does things by hand on a PostgreSQL with the very same settings and asks its log; `scripts/check-infrastructure.sh` asks the stand-in for AWS whether that log leaves the database.

**Still open:** the box, until a change made by hand on staging is seen in AWS's log and the email has come.

**Tests:** infrastructure test.

---

### Stage 12 — Sharing and client portal

Goal: share with people outside the company safely.

#### W12.1 — Share links

**Status:** Done (2026-12-29), before its stage (D-248) · **Features:** F12.1 · **Decisions:** D-014, D-248 · **Depends on:** W3.6, W5.4

**Scope:** expiring links, optional password, view-only or download, revocable; every open logged; only Manage holders (or a company setting) can share.

**Acceptance criteria**
- [x] An expired or revoked link shows the same page as a link that never existed: the same status and the same answer to the byte, for one that was ended, expired, or stopped for any other reason (`one_that_does_not_work_is_like_one_that_never_was`).
- [x] Each open is in the Activity log with time and IP address, written before anything is shown; so is each download (`someone_outside_looks_or_downloads`).

**Tests:** `tests/sharing.rs`; `tests/isolation.rs` for its routes; `tests/restore.rs`, `tests/personal_data.rs` and `tests/company_export.rs` for what they do with links; `tests/browser/sharing-flow.cjs`.

#### W12.2 — Client portal and requests through it

**Status:** Done (2026-12-30), before its stage (D-250) · **Features:** F12.2, F12.3 · **Decisions:** D-014, D-022, D-250 · **Depends on:** W12.1, W10.3

**Scope:** external users who see only Folders shared with them; they answer document requests by uploading, and uploads go through the full pipeline.

**Acceptance criteria**
- [x] An external user can't reach any route outside the portal: signed in as one, with a Folder opened to them, every route of the app is called with that company's own ids, and only the portal answers (`someone_outside_reaches_only_the_portal`).
- [x] A portal upload is scanned before anyone sees it: until the checks are done it is in nobody's Inbox and is no Document, and one that fails them never becomes one (`what_they_send_is_checked_and_waits_for_whoever_asked`).

**Tests:** `tests/portal.rs`; `tests/isolation.rs` for its routes and the sweep above; `tests/requests.rs`, `tests/activity_words.rs`, `tests/restore.rs`, `tests/personal_data.rs` and `tests/company_export.rs` for what they do with someone outside; `tests/browser/portal-flow.cjs`; two races in `scripts/large/at-once.cjs`.

#### W12.3 — Guest upload links

**Status:** Done (2026-12-30), before its stage (D-254) · **Features:** F12.4 · **Decisions:** D-254 · **Depends on:** W12.2

**Scope:** a one-time upload link for someone without an account; size and file-count limits; uploads land in the Inbox.

**Acceptance criteria**
- [x] The link works once and expires: the first file takes it for one browser, and in every other it is like one that never was; it stops when that person is done, a day after the first file or on its last day (`what_someone_sends_waits_for_whoever_made_the_link`, `a_link_that_may_not_work_opens_nothing`).
- [x] The uploader sees nothing from the company: its page says whose company it is, who asks and for what, and how much it takes. What became of a file is not said, not even that one was refused (`what_someone_sends_waits_for_whoever_made_the_link`), and no other page opens (`tests/isolation.rs`).

**Tests:** `tests/upload_links.rs`; `tests/isolation.rs`, `tests/company_settings.rs`, `tests/activity_words.rs`, `tests/restore.rs`, `tests/leaving.rs`, `tests/personal_data.rs` and `tests/company_export.rs` for what they do with one; `tests/browser/upload-links-flow.cjs`; a race in `scripts/large/at-once.cjs`.

---
### Stage 13 — Industry packs

Goal: one pack per paper-heavy segment (D-117). A pack ships only after its research; packs touching law, health or government also need professional review. The general pack (22 types, W2.3) is always on.

#### W13.1 — Pack framework and pack builder

**Status:** Done (2026-12-29, cloud-1), before its stage (D-238) · **Features:** F13.16 · **Decisions:** D-117, D-238, D-239 · **Depends on:** W2.3, W10.2, W11.1

**Objective:** Packs are setup data, not code, so we (and later partners) can add them without a release.

**Scope**
- A pack holds: Document types and fields, aliases, a Folder template, the word for a Project, reminder rules, retention suggestions with sources, and which Facts a type usually says (W14.13).
- A company can switch packs on, preview what they add, and remove unused parts.
- A pack builder for our staff; packs are versioned; updates never overwrite a company's own changes.

**Acceptance criteria**
- [x] Switching a pack on adds its types and Folders to that company only (`switching_a_pack_on_adds_what_was_ticked_to_that_company_only`).
- [x] A pack update leaves a company's renamed types as they are (`an_update_leaves_what_the_company_changed_as_it_is`).
- [x] A pack can be built and published without a code change (`a_pack_is_built_and_published_on_the_console`).

**Built:** `src/packs.rs` and `src/packs/builder.rs`, the pages "Industry packs" beside the Document types and in the staff console; migration `0098`. A pack is a draft until one of our staff publishes it with the password, and a published version never changes. An admin sees every part before it is added and ticks what they want; a retention period is shown as a suggestion and never ticked for them. What a company renamed, changed, retired or deleted stays so through every update.

**Left for later:** what is in the packs (W13.2–W13.16); checklists in a pack; packs written by partners.

**Tests:** `tests/packs.rs`, `tests/pack_builder.rs`, `tests/isolation.rs`, `tests/console.rs`, `tests/schema.rs`, `tests/leaving.rs`, `resources/js/lib/packs.test.ts`, `tests/browser/packs-flow.cjs`, a race and two pages in `scripts/large-database.sh`.

#### W13.2–W13.16 — The fifteen industry packs

Every pack item uses the same acceptance criteria:

- [ ] Its research task is done and its sources recorded (or "none needed" stated).
- [ ] Professional review done where the pack touches law, health or government.
- [ ] Document types, fields, Folder template, Project word, reminders and retention suggestions built in the pack builder.
- [ ] Retention suggestions each cite a source.
- [ ] Tried with at least one company in the segment, or a realistic test company, and its feedback recorded.

| ID | Pack | Feature | Project is called | Example Document types | Must be done first |
|---|---|---|---|---|---|
| W13.2 | Accounting, bookkeeping and audit | F13.1 | Engagement / Client | BIR 2307, 2316, returns, books of accounts, audited financial statements, SEC GIS, engagement letters | 8 types already catalogued (D-024); tax adviser answers (CT-03, CT-04) |
| W13.3 | Law firms | F13.2 | Matter | Pleadings, court orders and decisions, notarised documents, retainers, special powers of attorney, affidavits, exhibits | RS-03; lawyer answers (A13, OQ-010, OQ-022); D-025 |
| W13.4 | Construction, engineering, architecture | F13.3 | Project / Job | Drawings with revisions and Issue status, building permits, PCAB licence, contracts, change orders, progress billings, inspection reports, as-builts, warranties | RS-04 (OQ-023); D-025 |
| W13.5 | Government offices and LGUs | F13.4 | Case / Transaction | Letters with tracking numbers, resolutions, ordinances, disbursement vouchers, purchase requests and orders, permits issued | RS-01 (RK-91) |
| W13.6 | Clinics, hospitals and laboratories | F13.5 | Patient file / Case | Consent forms, lab results, referrals, PhilHealth claim documents, DOH licences, equipment calibration | RS-02 (RK-92) |
| W13.7 | Schools and universities | F13.6 | Student file | Enrollment forms, report cards, transcripts, diplomas, faculty files, DepEd or CHED permits | RS-06 (education records) |
| W13.8 | Real estate and property management | F13.7 | Property / Unit | TCT/CCT titles, tax declarations, deeds of sale, contracts to sell, leases, licence to sell, HOA documents | Lawyer review (CT-04) |
| W13.9 | Banks, lending, cooperatives, microfinance | F13.8 | Loan / Account | KYC documents, loan applications, promissory notes, mortgages, collateral documents | RS-05 (BSP, CDA, SEC, AMLA) |
| W13.10 | Insurance agencies and brokers | F13.9 | Policy / Claim | Policies, endorsements, claims documents | RS-06 (Insurance Commission) |
| W13.11 | HR, manpower, BPO (and every employer) | F13.10 | Employee 201 file | Employment contracts, SSS, PhilHealth and Pag-IBIG forms, BIR 2316, DOLE documents, IDs | Lawyer answers on labour retention (OQ-022) |
| W13.12 | Logistics, freight, customs brokers | F13.11 | Shipment | Bills of lading, airway bills, commercial invoices, packing lists, import entries, delivery receipts | RS-06 (customs retention) |
| W13.13 | Manufacturing, distribution, quality (ISO) | F13.12 | Product / Batch | SOPs, work instructions, controlled documents with approvals, QA records, certificates of analysis, FDA licences, calibration records | W10.1 approvals; ISO mapping ([Section 04](sections/04-iso-certification-strategy.md)) |
| W13.14 | Pharmacies and drug distributors | F13.13 | Branch / Batch | FDA licences, product registrations, dangerous-drugs records | RS-06 (FDA and dangerous-drugs rules) |
| W13.15 | NGOs, foundations, associations, HOAs, condominium corporations | F13.14 | Grant / Program | SEC registration, board resolutions, minutes, donor agreements, grant reports, membership records | — |
| W13.16 | Travel and immigration agencies | F13.15 | Client trip / Application | Passport and visa copies, bookings, application forms | RS-06 (identity documents) |

**Where W13.2 to W13.16 stand (2026-12-29, D-242 to D-245):** all fifteen are written, from [R24](research/R24-industry-packs.md) and [R25](research/R25-industry-packs-licensed-trades.md), in `database/packs/`; our staff start a draft from one on the console. Tests hold each to the builder's rules and have a made-up company take all of it (`tests/packs.rs`, `tests/pack_builder.rs`, `tests/browser/packs-flow.cjs`). Open for each: someone in such a company sees it, and the owner says to publish it. For all but W13.13 also: the lawyer and tax adviser on how long to keep what it adds (CT-03, CT-04). No box above is ticked for all fifteen, because they are shared.

**Suggested order:** accounting (W13.2) first, because its types are already catalogued and it matches our own company; then construction (W13.4), HR (W13.11) and real estate (W13.8), which need lawyer and tax answers but no regulator research; then the regulated packs as their research completes.

---

### Stage 14 — Intelligence, Recordant Memory and signing

Goal: AI help that stays opt-in and reviewed, Recordant Memory, and signing. All AI calls use a paid Claude API key under commercial terms; a company switches AI on; documents are never used for training (D-033, D-131). Nothing an AI proposes is saved until a person confirms it.

#### W14.1 — AI foundation: Claude API, opt-in, metering and cost cap

**Status:** Partly done, before its stage (2026-12-30, D-259): built and tested against a stand-in, off everywhere; waits for the account (CT-15) and the lawyer · **Features:** foundation for F14.1–F14.3, F14.12, F14.17 · **Decisions:** D-033, D-131, D-259; ADR 0009 · **Depends on:** W7.1, CT-15, PD-06

**Objective:** One safe way for every AI feature to call Claude.

**Scope**
- Calls to the Claude API over HTTPS from the queue worker, with timeouts, and with retries that are each counted. Plain HTTP and no streaming; D-259 says why not the official Rust kit, a beta since December 2026.
- A per-company switch, off by default, with a plain-language notice of what is sent, to whom and for how long, and what the provider says about training.
- Metering of tokens and cost per company and feature; a monthly cap per company that stops AI calls when reached.
- Only text from Documents the requesting user may open is ever sent; files never leave if the company is switched off.
- The API key is stored as a secret on the processing server, not in the web server.

**Acceptance criteria**
- [x] With AI off, no request reaches the API (`while_it_is_off_nothing_reaches_the_api`, over the network).
- [x] The cap stops calls and tells the admin (`at_the_limit_it_stops_and_the_admins_are_told`).
- [ ] Usage per company matches the API's own usage numbers in a test month. *Needs a month of real use, so the account (CT-15). `ai:used <year-month>` prints ours, in UTC as theirs are.*
- [x] A test proves text from a Folder the user can't open is never in a prompt (`what_someone_cannot_open_is_never_sent`).

**Tests:** `tests/ai.rs`, which asks a stand-in over the network; `tests/production_check.rs`, `tests/schema.rs`, `tests/isolation.rs`; the browser flow `ai`.

#### W14.2 — AI field extraction

**Status:** Partly done, before its stage (2026-12-30, D-262): built and tested against a stand-in, off everywhere like W14.1; how often it is right waits for the account · **Features:** F14.1 · **Decisions:** D-014, D-033, D-262 · **Depends on:** W14.1, W2.5

**Scope:** when someone asks for it, proposes document date, amount, TIN, supplier and reference number in the filing panel, each with its page and only when it stands there; the user takes each before saving; metered.

**Acceptance criteria**
- [x] Nothing is saved without a user's confirmation (`what_the_pages_say_is_proposed_and_nothing_is_saved`).
- [ ] Accuracy measured on a labelled test set and recorded. *Needs the account (CT-15) and labelled pages: against a stand-in the number would say nothing.*

**Tests:** `tests/proposals.rs`, the unit tests of `src/ai/on_page.rs`; `tests/isolation.rs`, `tests/schema.rs`; the browser flow `ai-details`.

#### W14.3 — Auto-suggest filing

**Status:** Pending · **Features:** F14.2 · **Decisions:** New · **Depends on:** W14.1, W6.3

**Scope:** suggests Document type, Folder, Contact and Project from content; only Folders the user can file into are suggested.

**Acceptance criteria**
- [ ] A suggestion never names a Folder the user can't file into.
- [ ] Suggestion accuracy measured on a test set.

**Tests:** feature tests; evaluation set.

#### W14.4 — Auto-split scans

**Status:** Done 2026-12-30, before its stage (D-249) · **Features:** F14.3 · **Decisions:** D-249 · **Depends on:** W3.7

**Scope:** splits one batch scan into Documents at blank pages or separator sheets; the user checks the split in the Inbox before filing.

**Acceptance criteria**
- [x] A 20-page batch with 4 separator sheets becomes 5 Inbox items, with the original batch kept. (`a_batch_of_twenty_pages_becomes_five_items_and_is_kept`, `the_scan_is_kept_until_one_of_its_papers_is_deleted`, `tests/browser/splitting-flow.cjs`)

**Built:** `src/splitting.rs`: what the worker finds of sheets and empty sides, the proposal, and the papers, each made of the scan's own pages and checked as any other file; the separator sheet, to download from the scanner guide; the screen for checking a split; the scan's own way out, with a paper that is deleted for good (migration 0106).

**Tests:** `tests/splitting.rs`, `src/splitting.rs`; `resources/js/lib/splitting.test.ts`; `tests/browser/splitting-flow.cjs`; a scan split, filed and taken out at once in `scripts/large/at-once.cjs`.

#### W14.5 — Barcodes, QR codes and table extraction

**Status:** Done (2026-12-27), before its stage (D-218) · **Features:** F14.4, F14.5 · **Decisions:** D-218 · **Depends on:** W4.1

**Scope:** reads barcodes and QR codes into details; extracts line items from invoices and statements as tables, proposed for confirmation.

**Acceptance criteria**
- [x] A QR code on a test receipt fills the reference number (`what_a_receipt_and_an_invoice_say_is_found`, `the_inbox_has_the_number_of_each_item`, `tests/browser/line-items-flow.cjs`).
- [x] Line items from a test invoice are extracted with their totals matching (`what_a_receipt_and_an_invoice_say_is_found`).

**Tests:** pipeline tests.

#### W14.6 — More reading engines

**Status:** Pending · **Features:** F14.6 · **Decisions:** D-049, D-131, D-185 · **Depends on:** W4.8

**Scope:** adds the later steps of D-185: picture and diagram descriptions through Claude (opt-in), and an optional self-hosted vision model (PaddleOCR-VL) on a GPU server; handwriting only through an opt-in engine. Added only when the benchmark shows a need.

**Acceptance criteria**
- [ ] The benchmark (W4.8) improves by the margin that justified the engine.
- [ ] A company that hasn't opted in sends nothing outside our servers.

**Tests:** benchmark; network test.

#### W14.7 — Unlock encrypted files

**Status:** Done 2026-12-29, before its stage (D-219) · **Features:** F14.7 · **Decisions:** D-048, D-219 · **Depends on:** W3.3

**Scope:** a user enters the password; a searchable Derived copy is made; the Original stays as it was; the password is not stored.

**Acceptance criteria**
- [x] After unlocking, the file is searchable; the password is in no log or table (`whoever_knows_the_password_unlocks_a_pdf`, `an_office_file_is_unlocked_too`, `the_password_is_nowhere`, `tests/browser/unlocking-flow.cjs`).
- [x] After unlocking, the file is previewable, and no longer once it is locked again (`the_copy_is_taken_away_with_its_text`).

**Built:** migration 0074, `src/unlocking.rs`, `src/jobs/unlock_file.rs`; qpdf and msoffcrypto-tool in the containers; "Unlock with password" on the Document page.

**Tests:** pipeline tests.

#### W14.8 — Per-user search suggestions

**Status:** Done 2026-12-27, before its stage (D-216) · **Features:** F14.8 · **Decisions:** D-067, D-216 · **Depends on:** W4.4

**Scope:** suggestions built only from Documents the user can open; no search terms stored.

**Acceptance criteria**
- [x] A word only in a Folder the user can't open is never suggested (leak test). Test: `nothing_closed_is_suggested`.

**Built:** titles under the Search box while someone types, by `search::suggestions`. No migration.

**Tests:** `tests/suggestions.rs`; `resources/js/lib/search.test.ts`; `tests/browser/search-flow.cjs`.

#### W14.9 — E-signatures and signature status

**Status:** The signature status is done, before its stage (2026-12-28, D-227). Open: signing, which waits for the lawyer (CT-04), and the Supreme Court link, whose address was not found (R23) · **Features:** F14.9, F14.13 · **Decisions:** D-014, D-031, D-227; Section 10 · **Depends on:** W2.11, RS-08

**Scope:** sign and request signatures after legal research; show whether a signed PDF's signature is intact, with the Supreme Court verification link where one applies.

**Acceptance criteria**
- [x] A tampered signed PDF shows "signature not intact". (`a_tampered_signed_pdf_is_shown_as_not_intact`, `a_change_after_signing_is_noticed`; the Inbox flow shows it.)
- [ ] The signing flow is reviewed by the lawyer before release.

**Tests:** signature tests; written record.

#### W14.10 — Document templates

**Status:** Done 2026-12-27, before its stage (D-217) · **Features:** F14.10 · **Decisions:** D-217 · **Depends on:** W6.2

**Scope:** generate letters and contracts from templates filled with Contact and Project data; the result is a new Draft Document.

**Acceptance criteria**
- [x] A generated document has the correct Contact and Project data and is filed as a Draft. Test: `what_is_made_has_the_right_data_and_is_a_draft`.

**Built:** `src/templates.rs` and `src/templates/word.rs`; the pages `/templates` and `/templates/{document}`, reached from a Contact, a Project and the template's own page; the file is made in the scan job. Migration 0071.

**Tests:** `tests/templates.rs`; `resources/js/lib/templates.test.ts`; `tests/browser/templates-flow.cjs`.

#### W14.11 — "Copy issued from [Company] records"

**Status:** Pending · **Features:** F14.11 · **Decisions:** D-029, D-030 · **Depends on:** CT-04

**Scope:** a stamped copy with this wording only after a lawyer approves it. Never a "Certified True Copy" (D-030).

**Acceptance criteria**
- [ ] Wording approved by the lawyer in writing before release.

**Tests:** written record; feature tests.

#### W14.12 — Memory schema: Facts with two dates, sources and typed values

**Status:** Done (2026-12-28), before its stage (D-222) · **Features:** F14.14, F14.15, F14.24 · **Decisions:** D-038, D-130, D-222; ADR 0009 · **Depends on:** W2.2, W5.1

**Objective:** The tables for Recordant Memory, with the rules enforced by the database.

**Scope**
- Facts with **valid time** (`valid_from`, `valid_to`, from the Document's own effective date) and **recorded time** (`recorded_at`, `invalidated_at`); half-open periods.
- A Fact row is never edited; a change ends it and links it to its replacement. Enforced by triggers, as for the Activity log.
- Every Fact links to at least one Official Version and page (`fact_source`); a repeat statement adds a source, not a duplicate.
- Typed values: dates, amounts with currency, numbers with units.
- Company-scoped with row-level security.

**Acceptance criteria**
- [x] Updating a Fact row's value fails in the database (`the_database_keeps_a_fact_as_it_was_recorded`).
- [x] A Fact with no source can't be committed (`the_database_keeps_a_fact_as_it_was_recorded`).
- [x] A source pointing at a Draft Version is refused (`the_database_keeps_a_fact_as_it_was_recorded`).

**Built:** migration 0077, `src/facts.rs`, `src/http/handlers/facts.rs`; the Facts panel of the Document page (`resources/js/components/document-facts.tsx`), a Facts page for each Contact and Project, and Facts on the Personal data page. People record them (D-222).

**Tests:** database tests; isolation tests.

#### W14.13 — Fact templates and subjects

**Status:** Partly done (2026-12-28), before its stage (D-224, D-225, D-239) · **Features:** F14.16, F14.27 · **Decisions:** D-130, D-224, D-225, D-239 · **Depends on:** W14.12, W13.1

**Scope:** per Document type, which Facts it holds and whether each has one value at a time (Lease: rent, start, end, lessor, lessee; Business permit: number, valid until); packs supply templates. Subjects: Contacts and Projects first, other things (a property, a court case, a permit) as needed; merging duplicates needs approval and can be undone.

**Acceptance criteria**
- [x] A Document's page offers the Facts its type usually says and nobody recorded from it yet, and only to whoever can record them (`a_documents_page_offers_what_its_type_says`).
- [x] Of what may be true several at once a second one is recorded without a question, and of everything else it is asked (`what_may_be_true_twice_is_asked_nothing`).
- [x] The lease template drives extraction of exactly its listed Facts (`what_an_official_version_says_is_proposed_and_a_person_records_it`, `what_no_page_says_is_never_proposed`).
- [x] An industry pack brings them with its types, and an update only the new ones (`a_type_brings_its_usual_facts`).
- [x] A subject merge can be undone, restoring both subjects and their Facts (`undoing_a_merge_gives_both_back_their_own`).

**Built:** the lists: migration 0078, `src/usual_facts.rs`, Usual Facts on the Document types page (`resources/js/components/usual-facts.tsx`) and what the Facts panel offers. Merging duplicate Contacts and Projects: migration 0079, `src/merges.rs`, "Merge duplicate" and "Merged duplicates" on their pages (`resources/js/components/merges.tsx`). From packs (D-239): in `src/packs.rs` and the pack builder. What AI looks for by a list: W14.14. **Left:** other things a Fact can be about, when a company needs one.

**Tests:** `tests/usual_facts.rs`, `tests/packs.rs`, `tests/merges.rs`, one in `tests/attaching.rs`; `resources/js/lib/facts.test.ts`; `tests/browser/document-types-flow.cjs`, `facts-flow.cjs` and `merges-flow.cjs`; the race of two merges in `scripts/large/at-once.cjs`.

#### W14.14 — Fact extraction

**Status:** Partly done, before its stage (2026-12-30, D-263): built and tested against a stand-in, off everywhere like W14.1; how often it is right waits for the account · **Features:** F14.17 · **Decisions:** D-033, D-131, D-263 · **Depends on:** W14.1, W14.13

**Scope:** when a Version becomes Official, Claude reads its text and proposes Facts with their dates and pages, following the type's template; metered; nothing saved until approved.

**Acceptance criteria**
- [x] Marking a lease Official creates proposals with page references (`what_an_official_version_says_is_proposed_and_a_person_records_it`).
- [ ] Extraction precision and recall measured on a labelled set of Philippine documents. *Needs the account (CT-15) and labelled Documents: against a stand-in the numbers would say nothing.*

**Built:** migrations 0121 and 0122, `src/fact_proposals.rs`, `src/jobs/read_facts.rs`; what a page says is checked by `src/ai/on_page.rs`.

**Tests:** `tests/fact_proposals.rs`; the unit tests of `src/ai/on_page.rs`; `tests/isolation.rs`, `tests/schema.rs`; the browser flow `ai-facts`.

#### W14.15 — Fact proposals and approval

**Status:** Done (2026-12-30), before its stage (D-263); off everywhere like W14.1 · **Features:** F14.18 · **Decisions:** D-130, D-263 · **Depends on:** W14.14

**Scope:** a review queue with each proposed Fact or change beside its source pages; approve or reject; the decision is logged; a person's decision is never overridden by a later automatic one.

**Acceptance criteria**
- [x] A rejected proposal is not proposed again from the same source, nor from a later Version of the same Document (`what_was_refused_is_not_proposed_again`).
- [x] Each approval is in the Activity log with the approver (`what_an_official_version_says_is_proposed_and_a_person_records_it`).

**Built:** "Proposed by AI" on a Document's page (`resources/js/components/proposed-facts.tsx`) and "Facts to check" on the Requests page.

**Tests:** `tests/fact_proposals.rs`, `resources/js/lib/fact-proposals.test.ts`; the browser flow `ai-facts`.

#### W14.16 — One value at a time, and amendments

**Status:** Done (2026-12-30), before its stage (D-222, D-263) · **Features:** F14.19 · **Decisions:** D-040, D-130, D-222, D-263 · **Depends on:** W14.15, W9.2

**Scope:** single-value Facts never overlap in time (PostgreSQL exclusion constraint with `btree_gist` on the valid period); filing an amendment proposes ending the old value on its effective date and starting the new one. Every change is one of: new, restated, ended, succeeded, corrected or retracted.

**Acceptance criteria**
- [x] Two overlapping rent values for one lease are refused by the database (`the_database_keeps_a_fact_as_it_was_recorded`, `one_value_is_held_for_a_day`).
- [x] Filing Amendment 2 proposes the succession with the right dates (`an_amendment_proposes_what_follows_with_the_right_days`). Someone who records it by hand is asked what became of the earlier value, and it ends the day before (`what_a_lease_says_is_answered_for_any_day`).

**Tests:** database tests; feature tests.

#### W14.17 — Fact timeline and "What did our records say on…"

**Status:** Done (2026-12-28), before its stage (D-222) · **Features:** F14.20, F14.21 · **Decisions:** D-130, D-222; OQ-042 · **Depends on:** W14.16, W14.19, PD-03

**Scope:** on a Document, Contact or Project: current Facts, an "as of" date picker, and each Fact's history with sources. A known-at view showing Facts as Recordant held them on a past date, for the people PD-03 names.

**Acceptance criteria**
- [x] The rent example in FEATURES.md answers correctly for today, for 1 June 2025, and for "what we held on" a date before a correction (`what_a_lease_says_is_answered_for_any_day`, `what_the_records_said_on_a_day_is_for_those_who_look_back`, `tests/browser/facts-flow.cjs`).
- [x] The known-at view is refused to users PD-03 excludes (`what_the_records_said_on_a_day_is_for_those_who_look_back`).

**Tests:** feature tests; time-query tests.

#### W14.18 — Search Facts by words and meaning

**Status:** Done (2026-12-29), before its stage (D-246) · **Features:** F14.22 · **Decisions:** D-130, D-246 · **Depends on:** W14.19, RS-07

**Scope:** PostgreSQL full-text search plus search by meaning (a local model chosen by RS-07, so no text leaves our servers; no pgvector, D-246), in one list, with the day and the reader’s Folders inside the query; on the Search page, beside the Documents.

**Acceptance criteria**
- [x] A Taglish question finds the right Fact in the evaluation set at the agreed rate: of 105 questions in English, Filipino and both, 85 % bring it first and 98 % among the five shown; 80 % and 95 % were agreed (`our_questions_find_the_right_fact_at_the_agreed_rate`, with the real model).
- [x] Embedding runs on our servers (network test): the container has no network at all (`it_reaches_nothing` in `tests/meaning.rs`).

**Tests:** evaluation set; network test (`tests/meaning.rs`, in a GitHub workflow of its own); `tests/fact_search.rs` for who finds what; `tests/browser/search-flow.cjs`.

**Not done:** the server for it. On AWS the web server would need 4 GB of memory in place of 2, which is the owner’s to decide; until then search goes by words alone.

#### W14.19 — Facts follow Folder access

**Status:** Done (2026-12-28), before its stage (D-222) · **Features:** F14.23 · **Decisions:** D-053, D-056, D-130, D-222 · **Depends on:** W14.12

**Scope:** a Fact is shown only if the user may open the Folder of at least one of its sources, and only those sources are shown; checked inside the query under row-level security; Fact views logged like Document views.

**Acceptance criteria**
- [x] A Fact whose only source is in a Confidential folder is invisible to everyone without that grant, in every list, count and search (`a_fact_is_known_to_whoever_can_open_a_source_and_to_nobody_else`).

**Tests:** leak tests; isolation tests.

#### W14.20 — Self-correction when Versions change

**Status:** Done (2026-12-28), before its stage (D-222) · **Features:** F14.25 · **Decisions:** D-038, D-130, D-222 · **Depends on:** W14.15

**Scope:** when a source Version is Withdrawn or Superseded, Facts resting only on it are flagged for review; nothing changes without approval.

**Acceptance criteria**
- [x] Withdrawing a lease's only Version flags its Facts and changes none of them (`a_fact_is_known_to_whoever_can_open_a_source_and_to_nobody_else`, `tests/browser/facts-flow.cjs`).

**Tests:** feature tests.

#### W14.21 — Facts leave with their Documents

**Status:** Done (2026-12-28), before its stage (D-222) · **Features:** F14.26 · **Decisions:** D-130, D-222 · **Depends on:** W14.12, W11.3, W11.4

**Scope:** disposal and erasure also remove the text of Facts that came only from those Documents; the rows, dates and log entries stay.

**Acceptance criteria**
- [x] After disposing a Document, its single-source Facts have no value text left, and the chain still verifies (`facts_leave_with_their_last_document`). Disposal (W11.3) deletes by the same database function.

**Tests:** feature tests.

#### W14.22 — Ask your documents

**Status:** Pending · **Features:** F14.12 · **Decisions:** D-033, D-131; New · **Depends on:** W14.18, W4.4

**Scope:** questions answered from permitted Documents and Facts only, with citations to page; opt-in per company; questions about a date use Fact search.

**Acceptance criteria**
- [ ] Every answer cites pages the user can open; an answer with no permitted source says it doesn't know.
- [ ] Questions are not stored beyond the session (D-067).

**Tests:** evaluation set; leak test.

---
### Stage 15 — Platform and growth

Goal: Recordant opens up to other software, phones, self-sign-up and paying customers. Pricing must be decided first (D-126).

#### W15.1 — Public API

**Status:** Done (2026-12-29), before its stage (D-240) · **Features:** F15.1 · **Decisions:** D-120, D-240 · **Depends on:** W9.8

**Scope:** per-company API tokens with scopes; the same permissions, company guard and logs as the app; rate limits; published reference documentation.

**What was built:** the Connections page, where a key is made for one piece of software, shown once and ended; `/api/v1`, with Folders, Documents and their files, Contacts, Projects, Links and sending files; and one description of it, for software at `/api/v1/openapi.json` and for people at `/api-reference`.

**Acceptance criteria**
- [x] Every API route is in the isolation route sweep (`every_route_is_in_the_sweep`, `company_a_never_reaches_company_b`).
- [x] A token sees no more than the user who created it (`a_key_sees_no_more_than_whoever_made_it`).

**Tests:** contract tests; isolation tests.

#### W15.2 — Webhooks

**Status:** Done (2026-12-29), before its stage (D-241) · **Features:** F15.2 · **Decisions:** D-120, D-241 · **Depends on:** W15.1

**Scope:** events for Document filed, marked official, withdrawn and others; signed payloads; retries; payloads carry IDs, not content.

**What was built:** each connection's maker gives an address on the Connections page and ticks what its software is told of, sends a test and changes the secret; `webhooks:send`, every minute, sends what waits, signed as Standard Webhooks describes; `/api-reference` says how a message is checked.

**Acceptance criteria**
- [x] A receiver can verify each payload's signature (`a_message_is_signed_and_holds_ids_alone`, `a_signature_is_as_the_standard_has_it`).
- [x] No payload contains document text or details beyond IDs and event type (`a_message_is_signed_and_holds_ids_alone`).

**Tests:** contract tests.

#### W15.3 — Integrations

**Status:** Pending · **Features:** F15.3 · **Decisions:** D-120 · **Depends on:** W15.1, W15.2

**Scope:** accounting and other business software link their records to Recordant through the API; first integration chosen by client demand.

**Acceptance criteria**
- [ ] One integration built and used by a real client.

**Tests:** integration tests.

#### W15.4 — Bulk import

**Status:** Done (2026-12-28), before its stage (D-220) · **Features:** F15.4 · **Decisions:** D-086, D-220 · **Depends on:** W3.3, W4.3

**Scope:** back-file migration from ZIP files, folder trees or cloud drives, with CSV details; every file through the full pipeline at back-file priority; quoted as projects.

**Acceptance criteria**
- [x] A 10,000-file import completes with a report of every file's result (`ten_thousand_files_have_a_report_of_each`, `each_file_is_filed_where_and_as_the_list_says`, `what_cannot_be_filed_waits_or_is_refused_and_is_in_the_report`, `tests/browser/import-flow.cjs`; and once for real, on 2026-12-28: 10,000 files through the browser, storage and the scan worker in 16.4 minutes on a development machine, each filed once and each in the report, while a file sent beside them was ready in 2.9 seconds).
- [x] New captures stay ahead of the import in the OCR queue (`what_people_send_goes_before_an_import`, `only_the_files_of_an_import_are_sent_behind`).

**Built:** migration 0075, `src/imports.rs`, `src/http/handlers/imports.rs`; the pages under `resources/js/pages/imports/`, `resources/js/lib/imports.ts` and the ZIP reader `resources/js/lib/zip-reader.ts`; the queue `scan-later` of the scan worker.

**Tests:** import tests.

#### W15.5 — Mobile app

**Status:** Partly done (2026-12-30), before its stage (D-252): what is open needs real phones and the owner · **Features:** F15.5 · **Decisions:** D-252 · **Depends on:** W15.1

**Scope:** scan, an upload queue that works offline, notifications. Not an app of a store and not through the public API (D-252): Recordant itself, on the phone's home screen.

**Acceptance criteria**
- [x] Scans taken offline upload when the phone reconnects (`tests/browser/scan-flow.cjs`: from the Scan page by itself, and from any other page after it was closed; `it stays while anything is missing, and goes on by itself`).
- [x] Nothing is lost when the phone closes the page to open its camera, and nothing leaves the phone before all of it has arrived (`tests/browser/scan-flow.cjs`, `resources/js/lib/scans.test.ts`).
- [x] The phone keeps nothing of the company but what was not sent, and shows it to its own person alone (`the_page_is_the_same_for_a_guest_and_for_someone_signed_in`, `pages and scans are given to their own person in their own company`).
- [ ] Tried on a real iPhone and a real Android phone, from the home screen, and written down in the [test record](SCANNER-TEST-RECORD.md).
- [ ] Notifications on the phone's own screen: only if the owner says yes to Google and Apple passing them on.

**Built:** `src/http/handlers/scan.rs`, `resources/views/scan.html`, `resources/js/scan/`, `resources/js/lib/scans.ts`, `scan-sending.ts` and `scan-pdf.ts`; `public/scan-worker.js`, `public/app.webmanifest` and `public/icons/` (a plain letter until there is a logo, D-119).

**Tests:** `tests/scan.rs`, `resources/js/lib/scans.test.ts`, `scan-pdf.test.ts`, `tests/browser/scan-flow.cjs`; on real phones by hand.

#### W15.6 — Self-sign-up and trial

**Status:** Pending · **Features:** F15.6 · **Decisions:** D-124 · **Depends on:** W15.7, CT-11

**Scope:** public sign-up, a trial company, onboarding steps; abuse checks.

**Acceptance criteria**
- [ ] A new company can sign up and file its first Document without our staff.

**Tests:** browser tests.

#### W15.7 — Plans, quotas and billing

**Status:** Blocked (pricing) · **Features:** F15.7 · **Decisions:** D-086, D-097, D-126 · **Depends on:** W7.2, the owner's pricing decision

**Scope:** storage and OCR allowances, online payment, invoices; prices set by the owner.

**Acceptance criteria**
- [ ] Quotas enforce the plan; invoices match usage.

**Tests:** billing tests.

#### W15.8 — Single sign-on

**Status:** In progress, before its stage (D-221): built; it opens when the owner has made our clients at Google and Microsoft, and SAML waits for a client who needs it · **Features:** F15.8 · **Decisions:** D-221 · **Depends on:** W1.6

**Scope:** Google and Microsoft sign-in, then SAML for larger clients; company admins can require it.

**Acceptance criteria**
- [x] A company that requires SSO refuses password sign-in for its users (`a_company_that_requires_it_refuses_a_password`, `it_holds_for_those_already_signed_in`, `no_other_session_works_in_the_company`, `tests/browser/sign-in-accounts-flow.cjs`).
- [ ] Someone signs in with a real Google account and a real Microsoft account on a server of ours. *Needs both clients (`infrastructure/README.md`).*
- [ ] SAML, when a client needs it.

**Built:** migration 0076, `src/single_sign_on.rs`, `src/http/handlers/single_sign_on.rs`, `resources/js/components/sign-in-accounts.tsx`; the command `company:allow-passwords` (`src/console/sign_in.rs`); what a session may open in `src/tenancy.rs`.

**Tests:** feature tests.

#### W15.9 — Filipino interface

**Status:** Partly done · **Features:** F15.9 · **Decisions:** D-253 · **Depends on:** W2.13

**Scope:** a Filipino interface beside English; per-user language choice.

**Acceptance criteria**
- [ ] Every screen has Filipino text, reviewed by a native speaker.

**Built:** all 2,362 texts of our pages have a Filipino text ([resources/filipino/words.json](../../resources/filipino/words.json)), and so do the 560 messages of the server, such as "Details saved" and what is wrong with a form ([resources/filipino/answers.json](../../resources/filipino/answers.json)). Someone chooses the language on the sign-in page or on their Account page, once `FILIPINO=true` is set on the web server.

**Still to do:**
- A native speaker reads both lists, and they are corrected. Then `FILIPINO=true` (`"filipino": true` in our AWS settings).
- The sentences of the Activity log and our emails are still in English.

**Tests:** `scripts/filipino.mjs` (how much has Filipino, and that every value has its place), `resources/filipino/texts.test.mjs`, `resources/js/lib/language.test.ts`, `resources/js/lib/answers.test.ts`, `tests/language.rs`, `tests/browser/language-flow.cjs`.

#### W15.10 — Partner and reseller accounts

**Status:** Pending · **Features:** F15.10 · **Decisions:** New (builds on D-124) · **Depends on:** W1.5, W15.7

**Scope:** accounting firms manage their clients' companies; partner staff join client companies by invitation, not by a hidden master key.

**Acceptance criteria**
- [ ] A partner sees only the client companies that invited them.

**Tests:** isolation tests.

#### W15.11 — Watch-folder agent or browser scanning

**Status:** Pending · **Features:** F15.11 · **Decisions:** D-015 · **Depends on:** a paying client insists

**Scope:** built only if a paying client insists; nothing is installed on client PCs otherwise.

**Acceptance criteria**
- [ ] A written client request exists before work starts.

---

### Stage 16 — Scale and enterprise

Goal: bigger search, more processing power and enterprise needs, each built only when its trigger happens.

| ID | Work item | Feature | Trigger (start only when) | Acceptance criteria |
|---|---|---|---|---|
| W16.1 | Search engine behind the search port | F16.1 | A D-064 trigger from W4.7 holds for two weeks | Meilisearch (or similar) passes the same contract and leak tests as the PostgreSQL adapter; the access filter still runs inside each query |
| W16.2 | Separate OCR server and autoscaling workers | F16.2 | The OCR backlog stays above its limit (W4.3) | Backlog returns under the limit at peak load; workers keep the W3.5 isolation |
| W16.3 | Per-company encryption keys | F16.3 | A contract requires it (D-059) | Each company's files use their own key; destroying the key makes the files unreadable (crypto-shredding test) |
| W16.4 | Philippine or government hosting | F16.4 | RS-01 and a client require it (D-076, D-117) | The environment from W7.7 runs on the required hosting and passes the Gate A infrastructure checks |
| W16.5 | Load test | F16.5 | About 1 million Documents in sight | Search, upload and preview times recorded at 1 million Documents and within the targets set before the test |
| W16.6 | Yearly penetration test and full rebuild drill | F16.6 | Yearly, from the first paying client | External test report with findings closed or accepted; rebuild done by someone who didn't write the runbook |
| W16.7 | ISO 27001 evidence | F16.7 | The company pursues certification (D-011, D-028) | Access, log and backup evidence can be produced for an auditor |
| W16.8 | Security hardening | F16.8 | Risk register review or a client requirement | Sandboxed in-browser PDF viewer, second scan engine, content disarm, stronger sandboxing (for example gVisor), Inbox rescans on new signatures, archive unpacking and SIEM export, each with its own test |
| W16.9 | Recovery extras | F16.9 | About 1 TB stored, or a client requirement (D-080; R19) | Per-company copy-back tool, a third backup copy with another provider, and cheaper storage replication, each tested by a restore |

**Status of every Stage 16 item:** Pending, but for one part of W16.8.

**W16.8, "Inbox rescans on new signatures":** done 2026-12-30, before its stage ([issue 87](https://github.com/Enriquez-Johnmark/recordant/issues/87), D-257), and for every stored file, not only the Inbox. `src/viruses.rs`, the job `storage.scan` (`src/jobs/scan_stored.rs`) and the commands `viruses:check` (every night) and `viruses:report`; `fixity:watch` tells people. Its test is `tests/viruses.rs`: a virus that becomes known later closes the file the next night and opens it again when the scanner was wrong, and no file waits more than 90 days. The other parts wait for their trigger.

---

## 9. Gate checklists

A gate is passed only when every item is checked with evidence. The owner signs each gate (PD-05).

### Gate 0 — Framework decision

- [x] All six D-122 criteria pass or partly pass, recorded in the spike report.
- [x] Owner's decision recorded: go on with Laravel for Rust (D-133, PD-01, W0.7).
- [x] CI green on the spike; its first run showed a failing test turns it red (Q1). The deliberate format, lint and type checks stay open under Q1.

**Gate 0 passed 2026-12-10.** Stage 1 can start once W0.8 is done. W0.8 is done except staging, which waits for a host (CT-08).

### Gate A — Own-company pilot

- [ ] Stages 0–7 built (W0.1–W7.7 done).
- [ ] Isolation suite green on the release being deployed (W1.11).
- [ ] Manual two-company check done (W7.8, D-091).
- [ ] Only our company is switched on.
- [ ] Hosting chosen and meeting D-125 (CT-08, W7.7).
- [ ] Processing server isolated (W3.5).
- [ ] Point-in-time restore and Original-file versioning on (W7.5, W3.1).
- [ ] Alerts going to the named on-call people (W7.6, CT-09).
- [ ] Inbox visibility enforced (W3.7, D-092).
- [ ] Our company has enough paper for a meaningful pilot (D-017).
- [ ] **Quality:**
  - [ ] `main` protected, with the CI jobs as required checks and review of critical code (Q1).
  - [ ] Coverage thresholds met; no unexplained surviving mutants in critical code (Q3).
  - [ ] Property tests for the built rules; every fuzz target run at least 1 hour with no open crash (Q4).
  - [ ] Schema, privilege and migration checks green; migrations tried on the anonymised data copy (Q5).
  - [ ] No open critical or high findings from dependency, code, container or ZAP scans (Q6).
  - [ ] Playwright suite green in three browser engines and at phone size (Q7).
  - [ ] Staging smoke tests green; rollback tried and recorded; release checklist used (Q8).

### Gate B — First external client

- [ ] Chain, digest, verification and fixity checks running in production (W8.1).
- [ ] Locked backups live and the first restore drill recorded (W8.2).
- [ ] Purge ledger working (W7.4).
- [ ] MFA enforced for admins (W8.3).
- [ ] Interim support policy written (W8.4).
- [ ] Exit runbook tested (W8.5).
- [ ] OCR benchmark and search-and-leak test passed (W8.6).
- [ ] Pilot report written (W8.6).
- [ ] NPC registration and DPO (CT-01); addendum, sub-processor list and incident procedure (CT-06).
- [ ] Lawyer review of the claims list, or open items recorded as accepted risks (CT-07).
- [ ] The guide for the people who use Recordant is in the app, and a lawyer has read what touches the law (W8.8).
- [ ] Final brand cleared: trademark and domain (CT-11, D-132).
- [ ] First client meets D-127; free-pilot terms in writing (CT-12, D-126).
- [ ] **Quality:** external security review done and a full ZAP scan run, with no open critical or high findings (Q6); every Gate A quality check still green on the release.

### Second-client gate

- [x] Support-access workflow with break-glass built and tested (W9.1; `tests/support_access.rs`).
- [ ] Second quarterly restore drill done (W9.8).
- [ ] First client stable for 6 weeks.
- [ ] Risk register reviewed ([Section 19](sections/19-risk-register.md)).
- [ ] Written promise not to start a second client earlier (D-109).
- [ ] **Quality:** every production bug since Gate B has a regression test (Q2, Q8); all quality checks green.

---

## 10. Company, legal and research tracks

These are not developer work, but work items depend on them. Owners and timing follow [Section 21](sections/21-implementation-roadmap.md).

### Company and legal tasks

| ID | Task | Who | Needed for | Decisions | Status |
|---|---|---|---|---|---|
| CT-01 | Check NPC registration; register as a processor; name a DPO. Start early: NPC processing time is unknown (RK-23) | Owner | Gate B (W8.7) | D-032, D-105, OQ-024 | Pending |
| CT-02 | Name a Philippine lawyer and tax adviser, with a budget | Owner | CT-03, CT-04 | D-027, D-105, OQ-036 | Pending |
| CT-03 | Session 1: claims A1–A6, privacy A7–A12, A22; tax B1–B6 (and A13 on law firms and cloud hosting) | Lawyer, tax adviser | Claims list, addendum draft, W11.1, W13.2 | D-027, D-034 | Pending |
| CT-04 | Session 2: A17–A30 (log retention, backups, exit, restore) and addendum review; later wording reviews (evidence pack, "copy issued") | Lawyer | Exit runbook, drill record, W11.1, W11.5, W14.11 | D-027, D-105 | Pending |
| CT-05 | A lawyer reads the cancelled Officetul agreement | Owner, lawyer | Before contacting former Officetul clients | OQ-032, RK-90 | Pending |
| CT-06 | Data processing addendum with 24-hour breach notice; published sub-processor list; written incident procedure; tabletop exercise | Owner, lawyer, on-call | Gate B (W8.7) | D-032, D-087 | Pending |
| CT-07 | Lawyer review of the claims list, or open items recorded as accepted risks | Lawyer, owner | Gate B (W8.7) | D-029 | Pending |
| CT-08 | Choose hosting that meets the requirements; settle the backup region | Owner, developers | Staging, W7.7, Gate A | D-125, D-187, OQ-030 | **AWS Singapore chosen (D-187).** Nothing bought and no account opened yet; the backup region and the rest are on hold |
| CT-09 | Name the on-call person and backup; prepare the runbook and break-glass kit | Owner | W7.6, Gate A | D-087 | Pending |
| CT-10 | Gather the OCR benchmark page set (240 pages, no client documents), as [OCR-BENCHMARK.md](OCR-BENCHMARK.md) says; owner calibration session | Owner and staff | W4.8 | D-050 | Pending |
| CT-11 | Trademark (IPOPHL) and domain checks for **Recordant** | Owner | Gate B, W15.6 | D-132, OQ-033 | Pending |
| CT-12 | Choose the first external client by D-127; agree free-pilot terms in writing | Owner | Gate B (W8.7) | D-126, D-127 | Pending |
| CT-13 | Copier check at the first client | Owner (at the client) | W10.4 | D-094, OQ-019 | Pending |
| CT-14 | Fill in the client document profile for the first client's segment | Owner | Benchmark page mix (CT-10); client shortlist | D-012 | Pending |
| CT-15 | Claude API account under commercial terms, a key for production, and a monthly spending limit | Owner | W14.1 | D-131 | Pending |

### Research tasks

| ID | Research | Needed for | Source | Status |
|---|---|---|---|---|
| RS-01 | Government: procurement rules, records law (RA 9470, National Archives disposition schedules), audit, hosting and data-residency expectations | W13.5, W11.1 (F11.8), W16.4 | RK-91, OQ-037 | Partly done 2026-12-29 ([R25](research/R25-industry-packs-licensed-trades.md)): the archives, services and procurement laws were read; the National Archives’ schedules, audit rules and hosting were not |
| RS-02 | Health: sensitive personal information and health-records rules | W13.6 | RK-92 | Partly done 2026-12-29 ([R25](research/R25-industry-packs-licensed-trades.md)): the laws have no period for health records; the DOH circular said to have one was not read |
| RS-03 | Law firms: client confidences and cloud hosting (CPRA s.27–28), client-file retention | W13.3 | A13, OQ-010, OQ-022, RK-26 | Partly done: [R08](research/R08-doc-types-law-and-construction.md) read the lawyers' code (L1, L2) and found no period for keeping files. Cloud hosting and copies after turnover are for the lawyer |
| RS-04 | Construction: drawing control, permits and retention | W13.4 | OQ-023 | Pending |
| RS-05 | Finance: BSP, CDA, SEC and AMLA record rules | W13.9 | Section 21 | Partly done 2026-12-29 ([R25](research/R25-industry-packs-licensed-trades.md)): the laws were read as first enacted; BSP and SEC circulars and later amendments were not |
| RS-06 | Other segments: education records, Insurance Commission, customs, FDA and dangerous drugs, identity documents | W13.7, W13.10, W13.12, W13.14, W13.16 | Section 21 | Partly done 2026-12-29 ([R25](research/R25-industry-packs-licensed-trades.md)): the laws for customs, insurance, pharmacies, schools and passports were read; their implementing rules were not |
| RS-07 | Embedding model for Filipino and Taglish (for example multilingual-e5-small or BGE-M3), benchmarked on our own question set | W14.18 | OQ-041 | Done 2026-12-29 ([R26](research/R26-search-by-meaning.md)): bge-m3 in 8 bits |
| RS-08 | E-signatures: Philippine law and the Supreme Court's e-notarisation rules | W14.9 | Section 10 | Partly done 2026-12-28 ([R23](research/R23-e-signatures-and-enotarization.md)): the Court's own pages could not be read, and signing in the app waits for the lawyer |
| RS-09 | Trusted time-stamping and whether DICT's PNPKI service is live | W11.6 | OQ-027 | Partly done 2026-12-28 (D-226): FreeTSA's terms allow our use; PNPKI's pages could not be read |

---

## 11. Definition of done

A work item is **Done** only when all of these hold:

1. Every acceptance criterion is checked, with evidence (test name, command output, or a written record).
2. The code is on `main`, has passed continuous integration, and was reviewed by a person where rule 12 in §2 applies.
3. The isolation suite passes, and any new route is in the route sweep.
4. Leak tests cover any new list, count, search, panel or notification.
5. Every new action writes the right log entries.
6. New screens pass the accessibility check and work on a phone-sized screen.
7. User-facing text follows the claims policy (D-029) and the [GLOSSARY.md](GLOSSARY.md) terms.
8. [FEATURES.md](FEATURES.md), this roadmap and any affected section or ADR are updated in the same change.
9. Coverage and mutation bars are met for any critical code it touches (Q3).
10. Every new rule has a property test, and every new parser of untrusted input has a fuzz target (Q4).
11. Every new migration passes the schema, privilege and linter checks and has run on the anonymised data copy (Q5).
12. Dependency, secret and code scans are clean, or each finding has a recorded decision (Q6).
13. Each user task it adds has an end-to-end test (Q7).
14. No test was skipped, ignored or retried to get a green run (Q2).

---

## 12. Keeping this roadmap true

- **One source of scope.** [FEATURES.md](FEATURES.md) says *what* Recordant does; this file says *how the work is cut and tracked*. A new feature goes into FEATURES.md first, then gets a work item here.
- **Update status in the same change** that completes the work. Never mark an item Done from a claim alone.
- **New decisions** go into [DECISION-LOG.md](DECISION-LOG.md) and are cited on the items they affect.
- **Blocked items** name what blocks them. When a `PD`, `CT` or `RS` item is settled, update every item that depends on it.
- **No dates or effort sizes** (D-123). If a date is ever needed, it is added outside this file.

---

## 13. Quality and verification track

This track makes sure bugs are caught before production: in the code, the features, security and the database. It runs alongside every stage; it is not a stage of its own. Each item has the same fields as a work item (§1). The gates in §9 name which quality checks must be met before each audience is reached.

**Principles**

- **Prove, don't claim.** A check that can't fail is not a check: every new check is shown to fail once on purpose before it is trusted.
- **The database guards the data.** Rules that matter (isolation, write-once, one Official version, no overlapping Facts) are enforced by PostgreSQL and tested there, not only in Rust.
- **The same checks everywhere.** CI and `scripts/check.sh` run the same steps; a pass on a developer machine means a pass in CI.
- **Nothing skips silently.** A test that cannot run fails, unless a written reason says why (as with `REQUIRE_STORAGE=1` for the upload tests).
- **Every production bug becomes a test.** The fix starts with a test that fails, and the test stays.

| ID | Item | Starts in | Status |
|---|---|---|---|
| [Q1](#q1--ci-on-every-push-and-stop-the-line) | CI on every push, and stop the line | Stage 0 | Partly done |
| [Q2](#q2--test-strategy-and-standards) | Test strategy and standards | Stage 0 | Done |
| [Q3](#q3--coverage-and-mutation-testing) | Coverage and mutation testing | Stage 0 | Partly done |
| [Q4](#q4--property-based-and-fuzz-testing) | Property-based and fuzz testing | Stage 1 | Partly done |
| [Q5](#q5--database-verification) | Database verification | Stage 0 | Partly done |
| [Q6](#q6--security-verification) | Security verification | Stage 0 | Partly done |
| [Q7](#q7--front-end-and-end-to-end-tests) | Front-end and end-to-end tests | Stage 0 | Done |
| [Q8](#q8--release-safety-and-production-verification) | Release safety and production verification | Stage 7 | Partly done |

#### Q1 — CI on every push, and stop the line

**Status:** Partly done · **Starts in:** Stage 0 · **Decisions:** D-122, RK-77 · **Depends on:** —

**Objective:** Every change to `main` is checked automatically, and a failing check is fixed before any other work.

**Scope**
- GitHub Actions workflow [`ci.yml`](../../.github/workflows/ci.yml) (named `CI`; it was `spike-ci.yml` while it covered only the spike) on every push to `main`, on pull requests, weekly (for new security advisories) and on demand. Three jobs:
  - **Rust:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` against PostgreSQL 16 and an S3-compatible server, with upload tests required to run.
  - **Front end:** `npm ci`, TypeScript type check, production build.
  - **Security:** see Q6.
- [`scripts/check.sh`](../../scripts/check.sh) runs the same checks locally. It is run before every push, because `main` has no required checks yet.
- Pinned versions everywhere: Rust toolchain (`rust-toolchain.toml`), `Cargo.lock`, `package-lock.json`, Laravel for Rust, and GitHub Actions by full commit SHA.
- **Stop the line:** when CI on `main` is red, the next commit is the fix. Nothing else is pushed until it is green.
- **Before Gate A:** `main` becomes a protected branch. Changes arrive through pull requests with the CI jobs as required checks, and a person reviews guard, search, log, pipeline and access code (§2 rule 12). This changes the current direct-to-`main` way of working, so it is an owner decision at that time.
- The workflow moved with the app to `app/` in W0.8 (the app is at the repository root since D-136) and was renamed from `spike-ci.yml` to `ci.yml`.

**Acceptance criteria**
- [x] CI workflow runs all three jobs on every push to `main`.
- [x] Upload tests fail instead of skipping in CI (`REQUIRE_STORAGE=1`).
- [x] `scripts/check.sh` runs the same steps as CI.
- [x] Every GitHub Action is pinned to a full commit SHA.
- [x] CI on GitHub is green: all 28 tests run, none skipped or ignored. Its first run was red and found a real bug: parallel migrations raced to create the database roles on a brand-new server. The bug was reproduced locally on a fresh server, fixed, and CI went green.
- [x] A failing test turns CI red (shown by that first run).
- [x] A deliberate break is shown to fail each check, then removed: `scripts/check-the-checks.sh` does this for 11 checks in a throw-away copy (format, lints, tests, schema, managed PostgreSQL, types, front-end lint, coverage, AGPL licence, ignored tests, Semgrep), weekly and whenever a check changes.
- [ ] Before Gate A: branch protection with required checks and review is on.

**Tests:** the CI runs themselves; the deliberate-failure record.

#### Q2 — Test strategy and standards

**Status:** Done · **Starts in:** Stage 0 (before W1.1) · **Decisions:** D-052, D-056, D-175, RK-77 · **Depends on:** Q1

**Objective:** One written standard for what is tested, at which level, and how, so every developer tests the same way.

**Scope**
- [`TESTING.md`](../../TESTING.md) describes the rules, the Laravel for Rust test tools, what each kind of change needs, and the test levels:

  | Level | What it proves | Example | Tool |
  |---|---|---|---|
  | Unit | One function or module is correct | TIN normalisation | `#[laravel::test]` with no parameters |
  | Feature (HTTP) | A route works end to end inside the app, with permissions | Filing an Inbox item | `#[laravel::test]` with `app: Application`; `app.get/post`, `acting_as`, `assert_inertia`, `assert_invalid`, database assertions |
  | Database | PostgreSQL itself enforces a rule | Write-once trigger refuses an update | `refresh_database` copy; queries inside `tenancy::within` as the restricted role |
  | Isolation | Company A never sees company B | Route sweep with foreign IDs | Two companies per test; `.missing(...)` on page props |
  | Leak | Lists, counts, search and empty states reveal nothing unpermitted | A word only in a Confidential folder | As isolation, plus search and count assertions |
  | Contract | Two implementations behave the same | Search port adapters | One test body run against each adapter; `app.swap` |
  | Property | A rule holds for thousands of generated cases | One Official Version per Document | `proptest` (Q4) |
  | Fuzz | Untrusted input never crashes or misbehaves | File-type sniffing | `cargo fuzz` (Q4) |
  | End-to-end | A person's whole task works in a real browser | Upload, scan, file, preview | Playwright (Q7) |
  | Restore and drill | Backups and runbooks actually work | Monthly restore check | Scripted drill (Q8) |

- Rules:
  - Every acceptance criterion in this roadmap names the test that proves it.
  - A bug fix starts with a test that fails before the fix and passes after.
  - No `#[ignore]` or skipped test without a written reason and an issue to remove it; CI lists ignored tests.
  - A flaky test is a bug: it is fixed or removed the same day, never retried until it passes.
  - Tests use no real client documents. Test files are made for the purpose or come from public sources with their licence noted.
  - Time, randomness and IDs in tests are controlled (time travel, fixed seeds that are printed on failure).
  - Tests are independent and run in parallel, each on its own database copy (as in the spike).
- Laravel for Rust's own tools are the default: fakes (`mail::fake()`, `queue::fake()`, `storage::fake()`, `client::fake()` and others) and `app.swap` for outside services, `app.travel` for time, `app.command` for console commands, `app.resolve` for services. Each outside service also has one test against the real thing, or a faithful local copy, before Gate A (D-133).
- Test data builders (factories) for companies, users, Folders, Documents and Versions, so tests state only what matters.
- Coding agents get the same standard: `AGENTS.md` and the `testing-laravel-rust-apps` and `recordant-company-isolation` skills restate these rules, and `scripts/check-agent-skills.py` keeps them in step with the code (D-134).
- A test that guards a security or data rule is shown once to fail when the rule is broken on purpose (as done for the Inbox page test in W0.8); `cargo mutants` (Q3) makes this automatic.

**Acceptance criteria**
- [x] `TESTING.md` written, built on the Laravel for Rust test tools ([`TESTING.md`](../../TESTING.md)).
- [x] `TESTING.md` agreed by the owner, on 22 December 2026.
- [x] A CI step fails when a test is ignored without a reason (`scripts/check-ignored-tests.sh`, shown to fail on a bare `#[ignore]`).
- [x] Factories exist for the core records and are used by the Stage 1 tests: `fixtures` in [`src/testing.rs`](../../src/testing.rs), a function for each record (D-175).
- [x] Each Stage 1 work item's criteria map to named tests, and so does every ticked criterion of a later one; CI checks that what they name is there (`scripts/check-criteria.py`, D-175).

**Tests:** the CI ignored-test check; review record.

#### Q3 — Coverage and mutation testing

**Status:** Partly done · **Starts in:** Stage 0 · **Decisions:** RK-77, D-173 · **Depends on:** Q1, Q2

**Objective:** Measure that tests reach the code, and prove they would catch a wrong change, not just run it.

**Scope**
- **Coverage** with `cargo llvm-cov` in CI, line and branch:
  - **Critical code** (company guard and tenancy, access checks, log writer, file pipeline, search access filter, sign-in and MFA, purge and erasure): at least **95%** of lines and branches.
  - **All other Rust code:** at least **80%** of lines.
  - Coverage of critical code may not go down on `main`.
- **Mutation testing** with `cargo-mutants`: it changes the code on purpose (for example `>` to `>=`, or removes a check) and the tests must fail.
  - Critical code: **no surviving mutants**, unless each one is written down as equivalent (a change that can't alter behaviour).
  - Runs on changed critical files on every push, and in full weekly.
- Front-end logic (for example the resumable uploader) measured with Vitest coverage (Q7).
- Coverage is a floor, not a goal: a covered line without a meaningful assertion still fails mutation testing.

**Done in W0.8:** `cargo llvm-cov` runs the tests in CI and `scripts/check.sh`; [`scripts/check-coverage.py`](../../scripts/check-coverage.py) fails the build below the floors. Lines: 94.6% overall; tenancy 98.0%, sign-in 96.6%, Inbox 96.7%, uploads 95.6%, scanning 95.5%, MFA 93.6% (its remaining lines map library errors that cannot be triggered). Writing the tests that raised these numbers from 89.2% found that brute-force lockout, sign-out and upload ownership had no tests.

**Done (D-173):** `scripts/mutants.sh` changes the 25 critical modules one small change at a time, and a test must notice each. GitHub does it for what a push changed, and for all of it weekly (`.github/workflows/mutants.yml`). The first full run made over 700 changes and led to nine new tests and stronger checks in others: among them that failed sign-ins are counted for each address apart, that role changes and Version records take turns, and that a signed part address lasts 15 minutes. Three changes that cannot alter what the code does are listed with their reason. **Since 2026-12-28:** the critical code of later stages has joined, 73 modules and about 3,800 changes in all. One module can take over an hour, so a large push and the weekly run ended before every module had its turn; modules are now cut into pieces of about 30 changes, 12 shares for a push and 24 for the weekly run. **Open:** branch coverage, which needs a nightly Rust compiler.

**Acceptance criteria**
- [x] Coverage report in CI; thresholds enforced; the build fails below them (lines; branch coverage still to add).
- [x] Mutation testing runs in CI on critical code with zero unexplained survivors (`scripts/mutants.sh`, `.github/workflows/mutants.yml`, D-173).
- [x] A list of the critical modules is kept in `TESTING.md` (§7) and reviewed at each stage.

**Tests:** CI coverage and mutation jobs.

#### Q4 — Property-based and fuzz testing

**Status:** Partly done · **Starts in:** Stage 1 · **Decisions:** D-038, D-047, D-061, D-130, D-167 · **Depends on:** Q2

**Done:** property tests for every rule below, also that a restore leaves what no restore would have (`a_restore_leaves_what_no_restore_would_have`) and that an import of many files does what its check said (`an_import_does_what_was_said`), every route sent forms with some fields spoiled (`whatever_a_route_is_sent_it_answers`), and seven fuzz targets (`fuzz/`), run on each change to their code and every night (`.github/workflows/generated-cases.yml`). What the last three found: a CSV file could stop the check of an import when two files differ only in capitals, and a page with a space that does not break could not be shown among what a search found. **Open:** email (W10.4) gets its target when it is built, and the hour for each target is counted before Gate A.

**Objective:** Test rules against thousands of generated cases, and test every parser of untrusted input against hostile data.

**Scope**
- **Property-based tests** (`proptest`) for the rules the product depends on:
  - The access check equals a simple reference model, for random Folder trees, grants, Restricted folders and Confidential folders (model-based test).
  - At most one Official Version per Document after any sequence of state changes.
  - Identifier normalisation: any formatting of a TIN or invoice number finds the same record.
  - Hash chain: changing, removing or reordering any one entry is detected.
  - Facts: single-value Facts never overlap in valid time after any sequence of approvals (W14.16).
  - Purge-ledger replay after a restore leaves the same result as no restore.
- **Fuzz targets** (`cargo-fuzz`) for everything that reads untrusted input:
  - File-type detection and validation; upload part and completion handling; filename cleaning.
  - CSV import (Contacts, details); email parsing (scan-to-email); search query parsing.
  - Each target runs in CI for a short time on every push to its code, and for longer nightly.
- Any crash or failing case found becomes a permanent regression test.

**Acceptance criteria**
- [ ] Property tests exist for each rule listed above as its feature is built.
- [ ] Fuzz targets exist for each parser above as it is built, with a nightly run.
- [ ] Before Gate A: every fuzz target has run at least 1 hour in total with no open crash.

**Tests:** property tests; fuzz runs; regression tests from findings.

#### Q5 — Database verification

**Status:** Partly done · **Starts in:** Stage 0 · **Decisions:** D-052, D-061, D-075, D-101, D-121, D-174, D-176; ADR 0008 · **Depends on:** Q1

**Objective:** The database schema, its protections and every migration are checked automatically, so a database mistake never reaches production.

**Scope**
- **Done in W0.8** ([`tests/schema.rs`](../../tests/schema.rs), [`scripts/check-managed-postgres.sh`](../../scripts/check-managed-postgres.sh)): forced row-level security and a policy on every company table; references between company tables include `company_id`, and every id column has a foreign key unless listed; time-zone columns (framework tables listed as exceptions); exact table rights per role; no role with special powers; no security-definer function with a privileged owner; migrations run as an ordinary user, as on managed PostgreSQL. Each was shown to fail on a deliberate break. They found and fixed two bugs: the sign-in company lookup returned nothing under an ordinary owner, and an upload could point at another company's document.
- **Done in W1.2:** company queries fail closed without a company; the schema owner sees no company rows; company keys are ULIDs (checked from the catalog); roles come from provisioning, and the managed check logs in as `recordant_app` and runs `db:check-login`.
- **Done in W1.11:** `users` has forced row-level security scoped through memberships (D-135), checked from the catalog, by `a_company_sees_only_its_own_users` and by the managed check with the real app login.
- **Schema checks in CI** (queries against the migrated test database):
  - Every company table has `company_id`, forced row-level security and a policy using `app_company_id()`.
  - Foreign keys between company tables include `company_id`.
  - No `timestamp without time zone`; money columns are `numeric` with a currency, never floating point.
  - Write-once tables (Versions, Original files, log, Facts) have their blocking triggers.
- **Privilege tests:** the app role has no superuser, `BYPASSRLS` or table-owner rights; it can't `UPDATE` or `DELETE` log rows; the worker role can't read password hashes or MFA secrets; only the purge role may delete protected rows.
- **Migration tests:**
  - Every migration runs on an empty database and on a copy of realistic, anonymised data.
  - Schema changes follow "expand, then contract": add first, switch the code, remove later, so the previous app version still works during a deploy.
  - A migration linter (for example `squawk`) flags locking or unsafe changes (adding a column with a volatile default, creating an index without `CONCURRENTLY`).
  - A migration that can't be undone says so, with a backup point taken first.
- **Query checks:** the main queries (lists, search, access filter, log) are checked with `EXPLAIN` on realistic volumes, so a missing index fails a test rather than slowing production.
- **Done on 22 December 2026 (D-174):** [`scripts/large-database.sh`](../../scripts/large-database.sh) with 100,000 made-up Documents: the plan of every query behind the main pages, a backup restored and compared, new migrations tried on the last large database; [`scripts/check-migrations.sh`](../../scripts/check-migrations.sh), the linter. It found that the Activity page stopped answering at that size, and four more pages that read whole tables; all fixed (migration 0043).
- **Done on 22 December 2026 (D-176):** [`scripts/large/at-once.cjs`](../../scripts/large/at-once.cjs), the last step of the same script: three admins change the same things at the same moment through the real app, 24 ways. It found that a Folder made inside one being marked Confidential could stay open to admins without a grant, and several pairs of requests that ended in a server error; all fixed (migration 0044). Uploads finished twice, or cancelled while finishing, are in `tests/uploads.rs`.
- **Restore check in CI:** weekly, a backup is restored to a scratch database and the schema checks and a sample of row counts are run against it (complements W7.5).

**Acceptance criteria**
- [x] Schema checks run in CI and fail on a test table without row-level security (shown once on purpose, W0.8).
- [x] Privilege tests run in CI (exact rights per role, role powers, function owners).
- [x] Migrations run in CI as an ordinary user, on a new server, before the tests.
- [ ] Every migration has run on the anonymised data copy before it reaches production. *Until there is a production (CT-08), and so a copy, the weekly run tries new ones on 100,000 made-up Documents (D-174).*
- [x] The migration linter runs in CI: `squawk`, on every migration from 0043 on (D-174).
- [x] Before Gate A: query plans for the main queries recorded at 100,000 Documents, and checked weekly ([LARGE-DATABASE.md](LARGE-DATABASE.md), D-174).
- [x] Before Gate A: people changing the same things at the same moment never get a server error or break a rule; checked weekly and when what it checks changes (added on 22 December 2026, D-176).

**Tests:** database tests; migration tests; linter.

#### Q6 — Security verification

**Status:** Partly done · **Starts in:** Stage 0 · **Decisions:** D-047, D-051, D-052, D-058, D-103, D-138, D-170, D-177, D-178, D-258, RK-77 · **Depends on:** Q1

**Objective:** Known weaknesses in our code, our dependencies and our servers are found automatically, and the app is attacked on purpose before clients use it.

**Scope**
- **Dependencies:**
  - `cargo deny` ([`deny.toml`](../../deny.toml)): permissive licences only, no AGPL or GPL (D-051), crates.io only, and any security advisory, unmaintained or yanked crate fails.
  - `cargo audit`, `npm audit` (high and critical fail).
  - Weekly CI run, so new advisories are found even when nothing changes.
  - Automatic update pull requests (Dependabot or Renovate) for crates, npm packages and pinned GitHub Actions, each going through full CI.
- **Secrets:** gitleaks scans the full git history on every push. Secrets live outside the repository (`.env` is ignored; only `.env.example` is committed).
- **Code scanning:** CodeQL for TypeScript; Semgrep rules for Rust (for example SQL built from strings, missing company guard, `unwrap` in request handlers).
- **Containers and infrastructure:** every image scanned (Grype, D-258) and pinned by digest; infrastructure code scanned.
- **Running app (staging):**
  - OWASP ZAP baseline scan on every staging deploy; full scan before each gate.
  - Tests of security headers and cookies: CSP, HSTS, `X-Content-Type-Options`, `Secure`, `HttpOnly`, `SameSite`.
  - Authorisation matrix: every route called as every role, plus another company, with expected answers (extends the isolation route sweep, W1.11).
  - Rate limits and lockout tested (W1.3).
- **People:**
  - A short threat model per stage, reviewed when the stage starts.
  - An **external security review before Gate B** (*Recommendation*), and the yearly penetration test after (W16.6).
  - Critical and high findings fixed before the gate; others recorded with a decision.

**Acceptance criteria**
- [x] `cargo deny`, `cargo audit`, `npm audit` and gitleaks run in CI for the spike.
- [x] GitHub Actions pinned by full commit SHA.
- [ ] Automatic dependency update pull requests switched on (waits until changes go through pull requests, Q1).
- [x] CodeQL (Rust, TypeScript, workflows) and Semgrep (registry rules plus [`.semgrep/recordant.yml`](../../.semgrep/recordant.yml)) running in CI; any finding fails the run (W0.8). The CodeQL step lets through only two reviewed false positives, each limited by file: made-up passwords in the tests (`tests/`, `src/testing.rs`), and the one SHA-1 the breach check needs (`src/passwords.rs`, at most one finding). Either rule anywhere else, a second SHA-1, or any other finding still fails (D-138).
- [x] `npm audit signatures` checks the signature and provenance of every npm package (W0.8).
- [x] Container image scanning in CI (`scripts/check-images.py`, `.github/workflows/images.yml`, D-258): the four images our servers run, on every push that changes one, weekly and on demand. A high or critical weakness with a fix fails, and so does any known to be used in attacks, unless it is accepted with its reason and a day at most 90 days away.
- [x] Header and cookie tests in CI (`tests/headers.rs`, D-170): the content policy, HSTS, frames, referrer, copies, and `Secure`, `HttpOnly` and `SameSite`.
- [x] Authorisation matrix in CI (`tests/isolation.rs`): every route with another company's ids, by a role without the ability it needs, and every route that takes something in a Folder at every level, by admins and by people with only `use`.
- [x] Threat model of Stages 1 and 2 and what was built early ([THREAT-MODEL.md](THREAT-MODEL.md), D-177), each defence with its test; read again when a stage starts. `production:check` for a server's settings (`tests/production_check.rs`).
- [x] ZAP against the app the browser flows start on GitHub (`scripts/attack.sh`, D-178): every answer read, and every request sent again with attacks in it, weekly and on demand.
- [ ] ZAP baseline on staging deploys.
- [ ] Before Gate B: external security review done; no open critical or high findings.

**Tests:** CI security jobs; scan reports; review report.

#### Q7 — Front-end and end-to-end tests

**Status:** Done; each new screen brings its flow · **Starts in:** Stage 0 · **Decisions:** D-111–D-114, D-129, D-171, D-172 · **Depends on:** Q1

**Objective:** The screens work in every supported browser and on phones, for the tasks people actually do.

**Scope**
- **TypeScript strict mode** plus `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes` and the unused-code flags ([`tsconfig.json`](../../tsconfig.json)).
- **Linting with oxlint** ([`.oxlintrc.json`](../../.oxlintrc.json)): correctness and suspicious rules, React Hooks rules, `jsx-a11y` accessibility rules, TypeScript rules (no `any`, no non-null assertions), no `eval`; warnings fail, and a disable comment needs a reason and is reported when unused. oxlint replaces the planned ESLint because `typescript-eslint` does not support TypeScript 7, and keeping an older TypeScript only for linting would weaken the type check. A probe file with a conditional hook, `eval`, `any`, a missing list key, an image without `alt` and a clickable `div` was refused on every count.
- **Supply chain:** `npm audit signatures` checks the registry signature and build provenance of every installed package (Q6).
- **Unit tests** with Vitest for front-end logic, starting with the resumable uploader (`resources/js/lib/uploader.ts`).
- **End-to-end tests** with Playwright, against a running app, worker and storage, in Chromium, Firefox and WebKit, and at a phone screen size:
  - Sign in with MFA; idle logout.
  - Upload with a dropped connection and resume; virus-scan block; Inbox filing; next item selected.
  - Search, filters and snippets; download refused without the `download` ability.
  - Company switch; foreign IDs show "not found".
  - The spike's browser check (`tests/browser/inbox-flow.cjs`) becomes the first of these.
- **Accessibility:** axe checks inside the end-to-end tests; no serious or critical issues (WCAG 2.2 AA, §2 rule 11).
- No errors in the browser console during any end-to-end test.

**Acceptance criteria**
- [x] Linting (oxlint) and stricter TypeScript in CI and `scripts/check.sh` (W0.8). They found a real bug: a failed upload lost its file name in the list.
- [x] Unit tests for the uploader, including resume after a dropped part (`resources/js/lib/uploader.test.ts`; in Node's test runner, not Vitest, D-172).
- [x] The browser flows run in CI in Chromium, with phone sizes among them (`.github/workflows/browser.yml`, D-171). One had gone stale while they ran by hand, and running them on a slow machine found that a refused Contact or Project form left focus behind.
- [x] The same in Firefox and WebKit, on every push since every flow passed there on 22 December 2026; only the passkey flow, which needs Chromium's made-up device, is left out of them (`.github/workflows/browser.yml`, D-172). Firefox found that the Contacts import page scrolled sideways on a phone.
- [x] Accessibility and console-error checks in every end-to-end test: each page a flow takes a picture of goes through axe, and an error in the console fails the flow. The first run over the older pages found faint notices and Inbox rows, an upload bar without a name, and buttons that pointed at a form not yet there; all fixed.

**Tests:** Node's test runner; Playwright; axe.

#### Q8 — Release safety and production verification

**Status:** Partly done · **Starts in:** Stage 7 (staging from W0.8) · **Decisions:** D-085, D-087, D-125 · **Depends on:** Q1, W0.8, W7.7

**Objective:** A release can't break production unnoticed, and a bad release can be undone quickly.

**Scope**
- **Reproducible builds:** pinned toolchain, lock files and container images by digest; the same build artefact goes to staging and then production.
- **Staging first:** every release deploys to staging after green CI, runs smoke tests (sign in, upload, scan, file, search, download, log entry written), then goes to production.
- **Database before code:** expand-style migrations run first; the previous app version keeps working (Q5).
- **Rollback:** the previous release can be put back with one command; tried on staging before Gate A and after each change to the deploy process.
- **Feature flags** for risky features, switched on per company (for example AI features).
- **Watching production:**
  - Error tracking with no document content and no personal details in reports.
  - Health checks and alerts (W7.6).
  - Response-time budgets for the main pages and search, checked in CI against a fixed data set, so a slowdown fails before release.
- **After an incident:** a short written cause, a regression test, and a check that would have caught it.
- A release checklist kept in the repository and followed each time.

**Acceptance criteria**
- [ ] Staging deploys automatically from green `main`, with smoke tests.
- [ ] Rollback tried on staging and recorded.
- [ ] Error tracking and health checks running, checked to contain no document content.
- [x] Response-time budgets in CI: every main page answers within a second with 100,000 Documents, weekly and when what it reads changes (`scripts/large-database.sh`, D-174). Search is in it since W4.4 (D-204); three words that are on every page of every file may take three seconds there.
- [ ] Release checklist written ([RELEASING.md](../../RELEASING.md)) and used for the Gate A release.

**Tests:** smoke tests; rollback record; performance checks.
