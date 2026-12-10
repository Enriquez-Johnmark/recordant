# Re-plan: standalone app on Laravel for Rust

**Started and answered:** 2026-12-09. **Triggered by:** D-115 (Officetul agreement cancelled; the DMS becomes a standalone product) and D-116 (stack: Laravel for Rust with Inertia). **Outcome:** Round 17 answered as D-117 to D-128 (§5). The product was **Masinop** (working name); it was renamed **Recordant** on 2026-12-10 (D-132). Its complete scope is in [FEATURES.md](FEATURES.md).

This page is the impact register for the re-plan. It lists which of the 114 earlier decisions are **superseded**, which are **reopened** for Grilling Round 17, and which **still stand**. The reopened sections were rewritten on 2026-12-09 after Round 17. The Officetul name was removed from living documents. Historical decision rows and research notes keep their wording.

---

## 1. What changed

| | Before (D-002, D-007, D-010) | Now (D-115, D-116) |
|---|---|---|
| Product | "Officetul Documents", a module of the Officetul ERP | **Masinop**, a standalone document management web app (D-118) |
| Codebase | Inside the Officetul Laravel (PHP) codebase | Its own codebase on **Laravel for Rust** with **Inertia** |
| Login, users, companies, roles | Reused from Officetul | **Built by us** |
| Database | Shared Officetul MySQL 8.4 | Our own **PostgreSQL** with row-level security (D-121) |
| Links | To Officetul records (Expenses, Projects, Customers) | To built-in **Contacts and Projects** (D-120) |
| Customers and sales channel | Officetul's client base, sold as one-stop ERP | **Every paper-heavy organisation** in the Philippines (D-117) |
| Gate 0 | Senior partner approval, ERP questionnaire, repository access, code review | **Framework spike** passes or fallback chosen (D-122) |
| Scope and timeline | MVP, about 8 months, two developers | **Complete product** in stages, no dates (D-123, D-126) |

## 2. Laravel for Rust: what we know

**Verified fact** ([S-023, S-024](sources/SOURCE-REGISTER.md), read 2026-12-09):

- It is a **separate full-stack framework written in Rust** ("Laravel, reimagined in Rust"; Axum and Tokio underneath), not an extension of PHP Laravel. Created with `laravel new example-app --rust`.
- **Beta.** "Laravel for Rust is currently in beta. Releases before 1.0 may include breaking changes to APIs and configuration." Docs version 0.x. MIT licence.
- **Built in:**
  - Inertia with React, Vue or Svelte, plus SSR. New apps ship Inertia, React, TypeScript, Tailwind and Vite.
  - Models with compile-time typed columns, relationships and scopes. There is no Eloquent.
  - Queues on the database, Redis or SQS; scheduling; durable workflows.
  - Login, registration, email verification and social login (Google, GitHub, Microsoft); policies.
  - Local and S3-compatible storage; cache; notifications; broadcasting; parallel full-stack HTTP tests.
- **Databases:** PostgreSQL is the default. MySQL and SQLite are available as Cargo features.
- **Hosting:** "anywhere a Linux server runs". The framework recommends Laravel Cloud. The build needs Rust 1.99+, Node.js LTS and Git.

**Not found on the pages read (Open question, to prove in the spike):**
- MFA with an authenticator app or passkeys (D-058);
- resumable multipart upload direct to S3 (D-046);
- per-company row filtering hooks or row-level security support (D-052);
- database triggers and restricted database users in migrations (D-061, D-075, D-101);
- separate queue workers on another server with their own environment (D-099).

**Consequence:** every PHP package and pattern the design named no longer applies. That includes Eloquent and its morph map (D-075), Pest architecture tests (ADR 0001), spatie/owen-it (D-063) and `Documents\Contracts\*` (ADR 0001). The *rules* behind them still stand. Only the means changes.

## 3. Impact on earlier decisions

### 3.1 Superseded (marked in the decision log)

| Decision | Was | Why it no longer applies |
|---|---|---|
| D-002 | Sold as a module of the ERP | D-115: standalone product |
| D-007 | Native app inside the ERP: same menu, login and tenant | D-115 |
| D-010 | Built inside the Officetul codebase | D-115, D-116. Its component rule carries over into D-116 (ClamAV, OCRmyPDF/Tesseract, Gotenberg, Tika as components only) |
| D-013 | ERP questionnaire and code review before the build | No ERP to review. Replaced by the framework spike (Round 17 Q6) |
| D-096 | Officetul platform work by the Officetul maintainer | That work becomes **our build**: MFA and sessions, no "log in as", separate database users, a database version we choose |

### 3.2 Reopened for Round 17 (now decided, §5)

| Decision(s) | What is open | Round 17 |
|---|---|---|
| D-001, D-003, D-004, D-006, D-012 | Who the first customers are; how demand is validated without the ERP client base | Q1 |
| D-027, D-105, PROJECT-CONTEXT "People" | Is the senior partner still the business approver? Can the cancelled agreement's terms limit this work? | Q2 |
| Product name; D-103 (`officetul-files.com`); D-111, D-114 (Officetul menu and style) | Name, domains, the app's own navigation shell and visual style | Q3 |
| D-014 ("links to Officetul records"), D-019, D-020, D-021, D-023, D-069, D-072, D-093, D-098f/h, D-113; screens 5–6 | What a Link points to now; the Expenses report | Q4 |
| D-063 (`DATETIME(6)`), D-064, D-074, D-075, D-078; ADR 0002 | Database engine and search engine | Q5 |
| D-104, Gate 0 (Section 17 §6.4) | Proving the beta framework before the build | Q6 |
| D-005, D-089, D-109 timing | Team, Rust skills, re-estimate | Q7 |
| D-052, D-033, D-058, ADR 0003 | Accounts and companies we now own: sign-up, multi-company users | Q8 |
| D-076, D-077, D-080 | Hosting: AWS Singapore or Laravel Cloud | Q9 |
| D-018, D-086, D-088, D-097; Section 18 | Pricing and cost model for a standalone app | Q10 |
| D-017, D-091, D-108 | Pilot on our own app; first-client criteria without "uses Officetul Expenses" | Q11 |
| D-057, D-060, D-095, D-102, D-110 | Officetul wording and ownership; housekeeping | Q12 |

### 3.3 Still stand (product rules independent of Officetul)

D-008, D-009, D-011, D-015, D-016, D-022, D-024–D-026, D-028–D-032, D-034–D-051, D-053–D-056, D-059, D-061, D-062, D-065–D-068, D-070, D-071, D-073, D-079 (targets), D-081–D-085, D-087, D-090, D-092, D-094, D-098a–e/g/i–k, D-099–D-101, D-106, D-107, D-112.

"Officetul staff" in D-033, D-057, D-058, D-060 and D-095 now reads "our staff" (the vendor). The rule is unchanged.

### 3.4 Sections

| Section | Effect |
|---|---|
| 01 Business problem, 02 Market (was ERP-embedded apps), 13 Database and search, 14 Storage and server, 16 ERP integration and data model, 17 MVP scope, 18 Costs, 20 Architecture, 21 Roadmap | **Reopened.** Rewritten after Round 17 |
| 12 Security, 19 Risk register | **Updated.** Login, MFA and isolation are now ours; risks RK-86 to RK-90 added, RK-04 reopened |
| 03–11, 15 | **Stand.** Wording ("Officetul") fixed in the Q12 housekeeping |
| `design/` sketches | Screens 1–4 stand (content); screens 5–6 wait on Q4; navigation and style wait on Q3 |
| `questionnaires/erp-technical-questionnaire.md` | **Retired.** Kept for history |

---

## 4. Grilling Round 17: questions (answered, §5)

Each question has a recommended answer worded so "yes" accepts it.

**Q1. First customers.** Without Officetul's client base, who are the first customers?
*Recommended:* our own company first (D-017 stands), then **accounting and bookkeeping firms** as the first segment. They handle heavy BIR paper, the accounting pack is already designed (D-024), they serve many client companies (see Q8), and they are not law firms (D-108). Other industries follow after the pilot. Demand stays a hypothesis (D-006) until a client accepts paid or written free-pilot terms.

**Q2. Who approves, and what the cancelled agreement allows.**
- Does the senior partner still approve scope, budget and pricing?
- Does the cancelled agreement restrict reusing this discovery work, the Officetul name, or contacting Officetul's clients?

*Recommended:*
- Tell us who approves. If the senior partner is no longer involved, the project owner holds every gate.
- Until a lawyer reads the agreement, assume we **don't** use the Officetul name or approach Officetul clients through Officetul.

**Q3. Name and look.** Choose a working name now. Then:
- the download domain (D-103) becomes `<name>-files.com`;
- the app gets its own left-hand navigation: Inbox (with count), Folders, Search, Contacts/Projects, Admin;
- it uses a plain design system from the framework's React and Tailwind starter, in place of "Officetul's style" (D-114).

*Recommended:* yes. The brand is decided before the first external client.

**Q4. What Links point to.** Officetul records are gone.
*Recommended:*
- Add two light record types inside the app: **Contacts** (clients, suppliers, people) and **Projects/Matters**.
- Links (D-019) point to these. A future API and webhooks can let any accounting system register its records.
- Drop the "Expenses without an invoice or receipt" report (D-072) and screens 5–6 from the MVP. A "Contact or Project with missing documents" view can replace them later.
- Folders alone still grant access (D-093).

**Q5. Database.** We now own the database, so D-074's reason (one platform shared with Officetul) is gone.
*Recommended:* **PostgreSQL** (managed, Singapore), the framework's default:
- **row-level security** as a second, database-level backstop behind the fail-closed company guard (D-052);
- PostgreSQL full-text search behind the same search port (D-064; ADR 0002 superseded on the engine, kept on the port);
- `timestamptz(6)` in place of `DATETIME(6)`.

The search test (D-068) still decides whether a search engine is needed later.

**Q6. Prove the beta framework first.** Laravel for Rust is 0.x with breaking changes allowed.
*Recommended:* run a **2–3 week technical spike** as the first Gate 0 item, with written pass criteria:
1. resumable multipart upload direct to S3 quarantine (D-046);
2. a queue worker on a separate server with its own environment file (D-099);
3. Inertia React pages with the Inbox filing panel (D-112);
4. login with authenticator-app MFA and 60-minute idle sessions (D-058);
5. PostgreSQL row-level security, triggers, and an insert-only database user for log tables in migrations (D-061, D-101);
6. a two-company isolation test running in the parallel test suite (D-052).

After the spike:
- Pin the framework version and upgrade only deliberately, one release at a time, with the full test suite.
- **Fallback if the spike fails:** Laravel (PHP) with the same Inertia React pages, decided by the owner at the end of the spike.

**Q7. Team and timeline.** Who builds it, and do they know Rust?
*Recommended:*
- Keep two full-time developers (D-089), with at least one comfortable in Rust.
- Re-estimate after the spike.
- The scope **grows** with login, MFA, accounts, companies, contacts and projects, user admin, and later billing. It **shrinks** with no Officetul platform work, no code review, no morph-map migration and no MySQL upgrade.
- Until the re-estimate, treat the 8-month own-pilot date as void.

**Q8. Accounts and companies.**
*Recommended:*
- **Invite-only** in the MVP: we create each company and its first admin. Self-sign-up and online payment come after the first external client.
- One user may belong to **several companies**, with a company switcher. Accounting firms serve many clients.
- Every query is still company-scoped and fail-closed (D-052), with row-level security as the backstop (Q5).

**Q9. Hosting.**
*Recommended:* **AWS Singapore** for everything in the MVP: web, the isolated processing server (D-051, D-077), S3 with Object Lock, AWS Backup to a locked vault in a second region (D-080). This keeps the agreed backup and recovery design (D-079–D-085) unchanged. Revisit Laravel Cloud after the first client, if it offers a Singapore region and the controls in D-051, D-061 and D-080.

**Q10. Pricing.** The "included in Officetul" option is gone.
*Recommended:*
- Price per company per month, with storage and OCR-page allowances (D-086 stands).
- The first external client gets written free-pilot terms.
- Section 18 is redone with the full cost of a standalone app: web servers, a database we own, email sending, and no shared Officetul infrastructure.

**Q11. Pilot.**
*Recommended:*
- Our own company first, on the production app with only our company switched on, after the isolation suite passes (D-017, D-091 reworded).
- First-client criteria (D-108) drop "uses Officetul Expenses" and add "is an accounting or bookkeeping firm or an SME with heavy BIR paper" (per Q1).

**Q12. Housekeeping.**
*Recommended:*
- "Officetul staff" becomes "our staff" in D-033, D-057, D-058, D-060 and D-095.
- The Security log (D-102) is owned by us.
- Sections 01, 02, 13, 14, 16, 17, 18, 20 and 21 are rewritten after this round.
- The Officetul name is replaced across the workspace once Q3 is answered.
- ADR 0007 records the standalone stack and supersedes ADR 0001.

---

## 5. Round 17 answers (owner, 2026-12-09)

| Q | Owner's answer | Decision |
|---|---|---|
| Q1 | Every organisation with heavy paperwork: law, accounting, construction, government and more | D-117: 15 named segments, one industry pack each (FEATURES Stage 13); government and health need research first (RK-91, RK-92) |
| Q2 | Disregard Officetul; find a good name | D-118: working name **Masinop**; the senior partner's role is still open (OQ-036) |
| Q3 | Yes | D-119: own menu and plain starter design |
| Q4 | Disregard Officetul; build standalone | D-120: Links to built-in Contacts and Projects; expenses report dropped |
| Q5 | PostgreSQL | D-121: PostgreSQL with row-level security and full-text search; ADR 0008 |
| Q6 | Go ahead; list the features including OCR | D-122: framework spike first; [FEATURES.md](FEATURES.md) Stage 4 lists OCR |
| Q7 | Don't plan it; we will just build | D-123: no timeline or team plan |
| Q8 | Go ahead | D-124: invite-only; several companies per user |
| Q9 | Disregard hosting for now | D-125: deferred; requirements kept |
| Q10 | Disregard pricing; build the complete product, zero to final | D-126: [FEATURES.md](FEATURES.md) is the scope |
| Q11 | Yes | D-127: own pilot first; new first-client criteria |
| Q12 | Clean it up | D-128: Officetul removed from living documents; reopened sections rewritten |

**Name check (2026-12-09):** web searches found no existing software product called Masinop or Talaan. "Arkibo" is close to existing document apps (Arkive, Arhivix, Arkivia). This is not a trademark search (OQ-033).
