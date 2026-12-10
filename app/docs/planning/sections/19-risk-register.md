# 19 — Risk Register

## 1. Purpose

The **single home** for every risk to Recordant (D-110c): what could go wrong, how likely and how bad it is, what already reduces it, who watches it, and what sign says it is turning real. Other sections may mention a risk, but they point here.

## 2. Status

**Owner agreed (Round 15, D-106, D-107), 2026-10-21.** Source: [R22](../research/R22-risk-register-and-roadmap.md) Part A. The owner keeps this register; it is reviewed monthly during the build, at every gate, and within a week of any trigger firing. The Top 10 goes to the senior partner at each gate (D-106).

**Re-plan update, 2026-12-09 (D-115 to D-128):** RK-04 reopened; RK-86 to RK-95 added (**Recommendation** for L, I and mitigation until reviewed). In the clean-up (D-128), risks that only made sense inside the Officetul ERP were closed (D-115): RK-07, RK-43, RK-49 to RK-52, RK-56, RK-69, RK-71, RK-75 and RK-81 (§5). Risks that still apply to our own app moved from the "Officetul maintainer" role to Developers (RK-39, RK-45, RK-63, RK-84). Mitigations and triggers that relied on ERP records, questionnaire answers, the code review or month numbers now rely on Contacts and Projects (D-120), the framework spike (D-122), PostgreSQL (D-121) and gates, with no dates (D-123); hosting and pricing are deferred (D-125, D-126). See [REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md).

## 3. Executive Summary

- **92 risks:** 72 from the sections (RK-01 to RK-72), 13 new (RK-73 to RK-85) and 7 from the re-plan (RK-86 to RK-92).
- **Statuses (D-107, updated for D-115):** 45 Open, 15 Mitigated by design, 9 Accepted, 23 Closed (including 2 merges).
- **Top 5:**
  1. No market or sales channel of our own yet (RK-04).
  2. One company seeing another's files (RK-42).
  3. Weak demand (RK-01).
  4. The build slipping unnoticed, with no dates to slip against (RK-68).
  5. Approval arriving late, with the approver still open (RK-74).
- **Accepted on purpose** (each with a trigger): RK-08, RK-17, RK-18, RK-29, RK-31, RK-37, RK-54, RK-58, RK-85.
- **Merged:** RK-16 into RK-09, and RK-12 into RK-64.

## 4–6. Register

### 1. How to read the register

| Column | Meaning |
|---|---|
| **L / I** | Likelihood and impact: **L** (low), **M** (medium), **H** (high). **Estimate** for every row, including the rows whose source section gave a figure. |
| **Score** | L × I, with L = 1, M = 2 and H = 3. **6–9** = high, **3–4** = medium, **1–2** = low. |
| **Mitigation** | What the decisions already do about it, with decision IDs. |
| **Owner** | The role that watches the trigger and acts. Roles: Owner, Senior partner, Lawyer, Tax adviser, Developers, Ops on-call. |
| **Status** | **Open** (still live), **Mitigated by design** (the decisions remove most of it; residual risk watched), **Accepted** (a decision chose to live with it), **Closed** (gone, superseded or merged). |
| **Trigger** | The sign that the risk is turning real. Thresholds in triggers are a **Recommendation** unless a decision sets them. |

Categories: **Product/adoption**, **Security & privacy**, **Legal & compliance**, **Technical/integration**, **Delivery/schedule**, **Operations**, **Commercial**.

### 2. Register

**Verified fact:** the risk text, source and the decisions cited. **Estimate:** L, I and score. **Agreed (D-106, D-107):** owner and status. **Recommendation:** trigger thresholds.

| ID | Risk | Category | Source | L | I | Score | Current mitigation | Owner | Status | Trigger to watch |
|---|---|---|---|---|---|---|---|---|---|---|
| RK-01 | **Weak demand:** clients don't adopt or pay for Recordant | Product/adoption | 01 | M | H | 6 | Own pilot, then one client (D-017); the pilot is the validation (D-012); pilot measures (R20 10.4) | Senior partner | Open | Under half of our own staff use it weekly in the pilot; the first client declines paid terms |
| RK-02 | **Incumbent good enough:** clients stay on Drive or chat apps | Product/adoption | 01 | M | M | 4 | Lead with Links to Contacts and Projects (D-019, D-120) and industry packs (D-117) | Senior partner | Open | Pilot users still send scans by Viber or Drive; few Links created |
| RK-03 | **ISO over-claiming** ("ISO-certified software") | Legal & compliance | 01, 04 | L | M | 2 | Default claims rule (D-028); claims policy (D-029) | Senior partner | Mitigated by design | Any sales material says "ISO certified" |
| RK-04 | **Market too thin, no sales channel** (reopened by D-115): without Officetul's client base and one-stop sale, we must find and convince every customer ourselves | Commercial | 01, re-plan | H | H | 9 | Own pilot first (D-017, D-127); one industry pack per segment (D-117); demand stays a hypothesis (D-006) | Owner | Open | No external pilot client agreed within 3 months of Gate 0 |
| RK-05 | **Source quality:** some figures come from search excerpts | Commercial | 01 | H | L | 3 | Labels on every figure; re-check before external use | Owner | Open | A figure goes into a price sheet or client deck unchecked |
| RK-06 | No ERP channel information | Commercial | 01 | — | — | — | Closed by D-002, D-003 | — | Closed | — |
| RK-07 | Designing blind against an existing ERP's code | Technical/integration | 01 | — | — | — | No ERP code to design against (D-115); the framework risks are RK-86 and RK-87 | — | Closed (D-115) | A new ERP integration |
| RK-08 | **No pre-pilot validation:** wrong document assumptions surface late | Product/adoption | 01 | M | M | 4 | Client document profile (D-012); own pilot first (D-017) | Owner | Accepted (D-004, D-009) | Own pilot finds missing Document types or a missing workflow |
| RK-09 | **Clients destroy Paper originals** after scanning (merges RK-16) | Legal & compliance | 01, 03 | M | H | 6 | Never advise it (D-008); Paper original field on every type (D-026); claims policy (D-029); lawyer A2, tax B1 | Lawyer | Open | A client asks "can we throw the paper away now?"; tax adviser says scans can't replace 2307s |
| RK-10 | Scan-to-email abuse | Security & privacy | 01 | — | — | — | Channel moved to Should (D-094); approved senders, scanning and Inbox when built (D-015, D-047) | Developers | Closed (for the MVP) | Reopens when scan-to-email is scheduled |
| RK-11 | Scanners can't send email after Microsoft 365 / Google drop password-only device mail | Technical/integration | 01 | — | — | — | Superseded by D-094: no own mail service; upload and phone capture | — | Closed | Reopens with the OQ-019 copier check |
| RK-12 | Including Documents loses revenue | Commercial | 02 | — | — | — | Merged into RK-64 (same risk, more specific) | — | Closed (merged) | — |
| RK-13 | Opt-in link visibility exposes sensitive Documents | Security & privacy | 02 | — | — | — | Folders alone grant access in the MVP (D-093) | — | Closed (for the MVP) | Reopens when link-granted View is scheduled (OQ-025 answered) |
| RK-14 | **OCR quality too low** on poor scans, phone photos, receipts | Technical/integration | 02, 07 | M | H | 6 | Benchmark before Gate B (D-050); PaddleOCR then opt-in Azure fallbacks (D-049). Weakened: the low-OCR flag moved to Should (D-090) | Developers | Open | Benchmark keyword-hit rate below the owner's bar on receipts or phone photos |
| RK-15 | **Presets built on outdated rules** (OR change, PCAB cycle) | Legal & compliance | 03 | M | M | 4 | Labelled sources; presets are editable data (D-024); tax B1–B5, OQ-021 | Tax adviser | Open | A new BIR regulation on invoices; the tax adviser contradicts a preset |
| RK-16 | Clients scan and discard originals | Legal & compliance | 03 | — | — | — | Merged into RK-09 (same risk) | — | Closed (merged) | — |
| RK-17 | **Industry clients find the MVP too generic** | Product/adoption | 03 | M | M | 4 | Common fields now; packs later (D-025); accounting pack Could (D-090) | Owner | Accepted (D-025) | A law or construction firm is proposed as first client |
| RK-18 | **A deal needs ISO 27001** before we're ready | Commercial | 04 | L | M | 2 | ISO-ready controls (D-011); senior partner owns the goal (D-028) | Senior partner | Accepted (D-028) | A client or tender asks for a certificate |
| RK-19 | ISO effort competes with the MVP build | Delivery/schedule | 04 | — | — | — | ISO is a future goal, not blocking (D-028) | — | Closed (for the MVP) | Reopens if an ISO programme starts during the build |
| RK-20 | **Over-claiming legal effect** in sales or the UI | Legal & compliance | 10 | M | H | 6 | Claims policy and safe wording (D-029); lawyer A4 before launch | Senior partner | Open | Website or sales copy drafted before the lawyer review |
| RK-21 | A client presents an attested copy as a government CTC | Legal & compliance | 10 | — | — | — | No "Certified True Copy" feature (D-030) | — | Closed (for the MVP) | Reopens with "Copy issued from [Company] records" |
| RK-22 | **Processing alters signed PDFs** | Technical/integration | 10 | L | H | 3 | Write-once Original files (D-026, D-075); text sidecar only (D-031, D-049); PDF/A copy moved to Should (D-090) | Developers | Mitigated by design | A test shows a signed PDF's hash changing; PDF/A work starts |
| RK-23 | **Company not NPC-registered, no DPO** at launch | Legal & compliance | 11 | M | H | 6 | Pre-launch tasks are a Gate B item (D-032) | Senior partner | Open (OQ-024) | OQ-024 still unanswered at Gate A; NPC processing time unknown |
| RK-24 | **Slow breach notice** makes a client miss the NPC 72 hours | Security & privacy | 11 | L | H | 3 | 24-hour notice in the addendum (D-032); named on-call and backup (D-087); logs (D-060) | Ops on-call | Open | Incident procedure not written, or no tabletop exercise, before Gate B |
| RK-25 | **Exit data lingers in backups** | Legal & compliance | 11, 15 | M | M | 4 | 120-day cap (D-081); certificate with expiry date (D-083); purge ledger (D-084) | Lawyer | Mitigated by design | Lawyer (A23, A27) says copies must go sooner |
| RK-26 | **Law firms' duties** (CPRA s.27–28) conflict with cloud hosting | Legal & compliance | 11 | M | M | 4 | Lawyer A13; law-firm rider; law pack later (D-025) | Lawyer | Open | A law firm is proposed as first client |
| RK-27 | **Staff skip marking official**, Documents sit as Draft | Product/adoption | 05 | M | M | 4 | Filing default per type (D-036); "No Official version" saved filter (D-110). The expenses report that needed an Official version (D-072) was dropped (D-120) | Owner | Mitigated by design | In the own pilot, over 20% of record-type Documents still Draft after a week |
| RK-28 | **Wrong person marks official** | Product/adoption | 05 | L | M | 2 | Manage only (D-037); logged; withdraw and restore (D-038); approval chains next release | Owner | Mitigated by design | Pilot finds wrongly marked Official versions |
| RK-29 | **Trash grows forever** | Operations | 05 | M | L | 2 | No automatic purge by choice (D-041); meters shown (D-097); retention next release. No Trash bulk purge in the MVP (D-110) | Owner | Accepted (D-041) | Trash above 10% of a company's storage |
| RK-30 | **Converter vulnerabilities** (LibreOffice, Poppler, image libraries) | Security & privacy | 06 | M | H | 6 | One container per tool, no network, limits (D-051); patch routine (D-087) | Ops on-call | Mitigated by design | A critical CVE in a pipeline tool not patched within the routine |
| RK-31 | **Users need previews of store-only formats** (CAD, ZIP) | Product/adoption | 06 | M | L | 2 | Ask for the PDF plot (D-044) | Owner | Accepted (D-044) | Pilot users keep downloading store-only files to view them |
| RK-32 | Local hosting lacks multipart storage | Technical/integration | 06 | — | — | — | Singapore hosting with S3-compatible storage; no PH hosting (D-076) | — | Closed | — |
| RK-33 | **OCR backlog** after bulk scanning | Operations | 07 | M | M | 4 | Separate queue and progress status; dedicated 16 GB server (D-077); back-file scanning quoted as a project (D-086) | Ops on-call | Mitigated by design | OCR queue wait above a day |
| RK-34 | Cloud OCR fallback leaks data | Security & privacy | 07 | — | — | — | No cloud OCR in the MVP (D-049) | — | Closed (for the MVP) | Reopens if the benchmark forces Azure Read |
| RK-35 | **Malware that antivirus misses** reaches a user | Security & privacy | 12 | M | M | 4 | Fail-closed pipeline (D-047); isolation, page-image previews, forced downloads from a separate domain (D-051) | Developers | Mitigated by design | A user reports a harmful download |
| RK-36 | **Held files pile up** when the scanner fails unnoticed | Operations | 12 | M | M | 4 | Alert at 15 minutes; status shown (D-047, D-087) | Ops on-call | Mitigated by design | Held queue not empty for 15 minutes |
| RK-37 | **Admin accepts a malicious encrypted file** | Security & privacy | 12 | L | M | 2 | Warning, logged acceptance, never previewed (D-048) | Owner | Accepted (D-048) | — |
| RK-38 | Hosting lacks Object Lock | Technical/integration | 09 | — | — | — | AWS Singapore Object Lock; replicated to the backup account (D-076, D-080; OQ-026) | — | Closed | — |
| RK-39 | **The app connects to the database as an admin user**, so insert-only log grants can't be enforced | Security & privacy | 09 | M | H | 6 | Separate migration, app and purge database users (D-061, D-101), now our own build (D-128); proven in the framework spike (D-122, criterion 5); trigger backstop | Developers | Open | Spike criterion 5 fails, or the app's runtime database user can change log tables |
| RK-40 | **Log volume** grows faster than estimated | Operations | 09 | M | L | 2 | Views grouped per 10 minutes (D-060); measured in the own pilot | Developers | Open | Log rows per company well above the pilot estimate |
| RK-41 | **Over-claiming the log's legal weight** | Legal & compliance | 09 | M | M | 4 | "Tamper-evident" only once chain and digest run (D-061); D-029; lawyer A4, A19 | Senior partner | Open | "Tamper-evident" used before Gate B |
| RK-42 | **Cross-company leak** through a path the tests miss | Security & privacy | 12 | M | H | 6 | Fail-closed guard; isolation suite blocks releases; manual checks (D-052, D-091); no hints (D-056); 24-hour notice (D-032) | Developers | Open | Any isolation-test failure; any alert on a cross-company ID |
| RK-43 | An existing ERP's tenancy can't fail closed | Technical/integration | 12 | — | — | — | Companies and the guard are our own (D-124), with row-level security as a backstop (D-121); isolation stays in RK-42 | — | Closed (D-115) | — |
| RK-44 | Confidential folders orphaned | Operations | 12 | L | L | 1 | Admin can add themselves, logged and announced (D-055) | Owner | Mitigated by design | — |
| RK-45 | **Support access bypassed** by a "log in as" tool or direct database access | Security & privacy | 12 | M | H | 6 | No "log in as" in our build (D-057, D-128); no-content interim policy for client 1 (D-095); database audit plugin next release | Developers | Open | An impersonation feature appears, or staff query production outside the Support-access workflow |
| RK-46 | Link visibility surprises a client | Security & privacy | 12 | — | — | — | Folders alone grant access in the MVP (D-093) | — | Closed (for the MVP) | Reopens with RK-13 |
| RK-47 | **PostgreSQL full-text search slow** at scale | Technical/integration | 13 | L | M | 2 | Swappable search interface and switch triggers (D-064, amended by D-121); load test before 1M Documents | Developers | Mitigated by design | p95 search time above 1.5 s for two weeks (D-064) |
| RK-48 | **Users expect typo tolerance** | Product/adoption | 13 | M | M | 4 | Zero-result counts (D-067); switch trigger (D-064). Weakened: Taglish synonyms moved to Should (D-090) | Owner | Open | Zero-result searches above 10% (D-064) |
| RK-49 | A server-wide full-text setting change rebuilds other apps' indexes | Technical/integration | 13 | — | — | — | Our own PostgreSQL database, shared with no other app (D-115, D-121) | — | Closed (D-115) | — |
| RK-50 | The MySQL upgrade is larger than expected | Technical/integration | 13 | — | — | — | No MySQL: PostgreSQL chosen (D-121 supersedes D-074, D-078) | — | Closed (D-115, D-121) | — |
| RK-51 | An existing ERP's key types or module layout differ | Technical/integration | 16 | — | — | — | Our own codebase and data model (D-115, D-116) | — | Closed (D-115) | — |
| RK-52 | The morph map affects every ERP app storing class names | Technical/integration | 16 | — | — | — | No shared ERP tables; Links point to our own Contacts and Projects (D-120) | — | Closed (D-115) | — |
| RK-53 | **Mass deletes of Contacts or Projects** leave Links unflagged | Technical/integration | 16 | M | L | 2 | Nightly consistency check (D-075); "deleted" rule (D-069, D-120) | Developers | Mitigated by design | Nightly check finds unexplained gaps |
| RK-54 | **"Permanently deleted" file still exists** (shared stored copy) | Legal & compliance | 16 | L | M | 2 | Sharing only within one company (D-070); certified deletion next release reports it | Owner | Accepted (D-070) | An erasure request hits a shared copy |
| RK-55 | **Link labels name people** and outlive erasure | Legal & compliance | 16 | L | M | 2 | Lawyer OQ-029; blank the label on erasure | Lawyer | Open | First data-subject erasure request |
| RK-56 | Documents spans two providers | Operations | 14 | — | — | — | No ERP on another provider; the app's hosting is chosen as a whole later (D-125) | — | Closed (D-115) | The chosen hosting splits the app across two providers |
| RK-57 | **Container images don't run on ARM** (about 24% more cost) | Technical/integration | 14 | L | L | 1 | Check before choosing server types | Developers | Open | A tool image fails on ARM |
| RK-58 | **A client or the lawyer requires Philippine hosting** | Legal & compliance | 14 | L | M | 2 | Revisit hosting (D-076, amended by D-125: deferred); Alibaba or Huawei Manila to research | Lawyer | Accepted (D-076) | Lawyer A12 or a client contract requires it |
| RK-59 | **OCR slower** than the laptop estimate | Technical/integration | 14 | M | M | 4 | Benchmark on the real server class (D-050); OCR server at growth (D-077) | Developers | Open | Benchmark pages per minute below the cost model |
| RK-60 | **A restore brings back erased data** | Legal & compliance | 15 | L | H | 3 | Purge ledger replayed before anyone logs in (D-084) | Ops on-call | Mitigated by design | A drill shows ledger replay failing |
| RK-61 | **Backups silently stop** | Operations | 15 | L | H | 3 | Daily health check; monthly automatic restore (D-085) | Ops on-call | Mitigated by design | A missed daily check |
| RK-62 | **No infrastructure as code**, so a region rebuild takes far longer than 2 days | Operations | 15 | H | M | 6 | Infrastructure as code before the own-company pilot (FEATURES F7.12); disaster target published only after a rebuild (R20 C-15) | Developers | Open | Gate A approaches with the environment set up by hand |
| RK-63 | **Lost application key** (`APP_KEY` or the framework's equivalent) makes encrypted columns unreadable | Operations | 15 | L | H | 3 | Secrets backed up outside the server; break-glass kit with the senior partner (D-087) | Developers | Open | A restore drill finds secrets only on the server |
| RK-64 | **Prices below the fixed floor** (merges RK-12) | Commercial | 18 | M | M | 4 | Pricing deferred (D-126); break-even figures to the senior partner when it reopens (D-088, meeting guide 18) | Senior partner | Open | Price set below about ₱1,500 a company with fewer than 16 companies expected |
| RK-65 | **Storage tail:** no automatic purge, costs grow forever | Commercial | 18 | M | M | 4 | Meters shown per company (D-086, D-097); quotas wait for pricing (D-126) | Senior partner | Open | A company passes the planned allowance before quotas exist |
| RK-66 | **Cost estimates wrong** (OCR speed, ARM, VAT credit) | Commercial | 18 | M | M | 4 | Re-run the model after the pilot and the benchmark | Owner | Open | Benchmark or pilot hours differ from the model by over 25% |
| RK-67 | **Ops time underestimated** | Operations | 18 | M | M | 4 | 12–16 hours a month budget; track actual hours (D-087) | Ops on-call | Open | Over 16 ops hours a month for two months |
| RK-68 | **Build slips silently** | Delivery/schedule | 17, R20 | H | M | 6 | Re-baselined (D-089), then dates dropped (D-123): the build follows the FEATURES.md stage order, and progress per stage is checked at each monthly review (D-106) | Owner | Open | A stage shows no progress between two monthly reviews; a client is quoted a date |
| RK-69 | ERP platform work lands on the Documents developers | Delivery/schedule | 17, R20 | — | — | — | That work is now our own build (D-128); its size is in RK-89 | — | Closed (D-115) | — |
| RK-70 | A confidential scan seen in a shared Inbox | Security & privacy | 17, R20 | L | M | 2 | Inbox visibility (D-092) | Developers | Mitigated by design | — |
| RK-71 | The ERP code review invalidates estimates late | Delivery/schedule | 17, R20 | — | — | — | No code review (D-013 superseded by D-115); the framework spike comes first (D-122); no estimates (D-123) | — | Closed (D-115) | — |
| RK-72 | **Senior partner can't fund two developers** | Delivery/schedule | 17 | M | H | 6 | No team plan for now (D-123); one-developer fallback (§12) | Senior partner | Open | Meeting guide 18 Q6 answered "one developer" |
| RK-73 | **Key-person dependency on the project owner** (§4) | Delivery/schedule | New | M | H | 6 | Repository trackers; runbooks (D-087) | Senior partner | Open | Owner away over two weeks; decisions waiting |
| RK-74 | **Senior partner approval delay** (§4) | Delivery/schedule | New | H | M | 6 | Meeting guide 18 ready; who approves after the re-plan is open, and the owner decides until told otherwise (OQ-036) | Senior partner | Open | OQ-036 still open when the framework spike ends |
| RK-75 | ERP questionnaire or repository access late | Technical/integration | New | — | — | — | No ERP questionnaire or repository access in a standalone app | — | Closed (D-115) | A new ERP integration |
| RK-76 | **Developers not available full-time** (§4) | Delivery/schedule | New | M | H | 6 | R20 §4.1 assumption 1 | Senior partner | Open | Developers not named when the spike starts; over 20% of a month on other work |
| RK-77 | **AI-assisted code weakens security-critical parts** (§4) | Technical/integration | New | M | H | 6 | Isolation suite blocks releases (D-052); architecture tests (D-075) | Developers | Open | The suite or review catches generated code bypassing the guard or search interface |
| RK-78 | **Holiday and tax seasons** cut capacity or client availability (§4) | Delivery/schedule | New | H | L | 3 | 80% productive week assumed (R20 §4.1) | Owner | Open | A gate or onboarding falls between 15 Dec and 6 Jan, in Holy Week, or (for an accounting client) Jan–15 Apr |
| RK-79 | **Staff don't change habits** at a pilot site (§4) | Product/adoption | New | M | M | 4 | Filing defaults (D-036); Inbox reviewer role (D-092); pilot measures | Owner | Open | Over 30% of Inbox items older than 7 days |
| RK-80 | **Lawyer and tax adviser not engaged in time** (§4) | Legal & compliance | New | H | M | 6 | Question list ready (D-034); Gate B allows recorded accepted risks | Senior partner | Open | Nobody named when the build starts |
| RK-81 | ERP-wide changes disrupt existing clients | Operations | New | — | — | — | No shared ERP: MFA, sessions and the database are ours from the start (D-128) | — | Closed (D-115) | A new ERP integration |
| RK-82 | **Sales outrun readiness** (§4) | Commercial | New | M | H | 6 | Gates (Section 17 §6.4); claims policy (D-029); D-095 | Senior partner | Open | A client is promised a start date before its gate is met |
| RK-83 | **Pilot feedback pulls Should items** in before Gate B (§4) | Delivery/schedule | New | M | M | 4 | Should list with "pilot shows one is essential" (D-090) | Owner | Open | More than one Should item promoted before Gate B |
| RK-84 | **Cloud owner account** held by one person or without MFA (§4) | Security & privacy | New | L | H | 3 | Separate backup account with locked vault (D-080); MFA for staff (D-058) | Developers | Open | The hosting root login is on a personal email or has no MFA when hosting is set up (D-125) |
| RK-85 | **No break-glass for the first client** (§4) | Operations | New | L | M | 2 | Accepted trade-off of D-095 | Owner | Accepted (D-095) | An incident with the client's admin unreachable |
| RK-86 | **Beta framework breaks or stalls** (re-plan): Laravel for Rust is 0.x and "may include breaking changes"; an upgrade forces rework, or a fix we need never ships | Technical/integration | Re-plan | H | M | 6 | Spike first (D-122); pin the version (spike pins `=0.3.0`); business rules also enforced in the database (constraints, triggers, row-level security) and in tests, so they survive a framework change | Owner | Open | A release breaks the build, or a needed fix is unreleased for over a month |
| RK-87 | **Missing framework capability** (re-plan): MFA/passkeys, resumable S3 upload, row-level security, triggers or separate workers are not supported, and no Rust or PHP package fills the gap | Technical/integration | Re-plan | M | H | 6 | The spike tests each one with written pass criteria; fallback to Laravel (PHP) with the same Inertia pages, decided at the end of the spike. **Spike 2026-12-09:** all six criteria pass on one machine; MFA (`totp-rs`) and multipart upload (AWS SDK) are filled by standard crates ([report](../../../../spike/report/SPIKE-REPORT.md)); worker server and bucket permissions still to repeat on real infrastructure | Developers | Open | Any spike criterion fails |
| RK-88 | **Rust skills and speed** (re-plan): the team or AI-generated code is slower in Rust (compile times, borrow checker, fewer examples), so estimates slip | Delivery/schedule | Re-plan | M | M | 4 | The spike shows the real pace first (D-122); no dates are promised (D-123); human review of guard, search, log and pipeline code (RK-77) | Owner | Open | The spike runs past twice its planned 2–3 weeks (D-122) |
| RK-89 | **Wider scope we now own** (re-plan): login, MFA, sessions, accounts, companies, user admin, contacts and projects, and later billing were Officetul's | Delivery/schedule | Re-plan | H | M | 6 | Invite-only accounts at first; self-sign-up and billing in a later stage (D-124, FEATURES Stage 15); use the framework's built-in auth | Owner | Open | Accounts and admin work exceed 20% of the build |
| RK-90 | **Cancelled agreement limits reuse** (re-plan): its terms may restrict this discovery work, the Officetul name, or contacting Officetul's clients | Legal & compliance | Re-plan | M | H | 6 | Don't use the Officetul name or approach its clients through Officetul until a lawyer reads the agreement (D-118, Round 17 Q2) | Owner | Open | Any notice or claim from Officetul |
| RK-91 | **Government is a different market** (D-117): procurement rules, records law (RA 9470 and National Archives disposition schedules), audit, and hosting or data-residency expectations may block a cloud product | Legal & compliance | Re-plan | M | H | 6 | Government pack (F13.4) and government hosting (F16.4) ship only after research; no government client before that research | Owner | Open | A government office asks to onboard before the research is done |
| RK-92 | **Health and other sensitive records** (D-117): clinics, hospitals, banks and HR files hold sensitive personal information with stricter handling | Security & privacy | Re-plan | M | H | 6 | Packs F13.5, F13.8 and F13.10 ship only after research and lawyer review; Confidential folders, MFA and logs apply to everyone | Owner | Open | A health or finance client asks to onboard before its pack review |
| RK-93 | **Row-level security gives false comfort**: a job or query runs as a role that bypasses RLS, or the company setting leaks across pooled connections | Security & privacy | 16, 20 | M | H | 6 | Forced RLS; company set per transaction; only migration and purge roles bypass; isolation suite also run with RLS alone (Section 16) | Developers | Open | Any test passes with the code guard off but RLS bypassed |
| RK-94 | **Search syntax surprises**: PostgreSQL reads "or" as an operator, and splits identifiers such as 2550Q or OR#4521 unexpectedly | Technical/integration | 13 | M | M | 4 | Query helper turns aliases into type filters before parsing; identifier table and trigram matching (D-066); search test (D-068) | Developers | Open | Search test misses on aliases or identifier formats |
| RK-95 | **Wrong company in view**: a person in several companies sees one company's data while working in another (two tabs, stale switcher) | Security & privacy | 16, 20 | M | M | 4 | Company checked on every request; switching regenerates the session (Section 20); open question on company in the URL | Developers | Open | A user reports seeing another company's items after switching |

### 3. Top 10

Ranked by score, then by impact, then by how soon the risk can bite. **Estimate** for every ranking.

| # | ID | In plain language | Why this L and I |
|---|---|---|---|
| 1 | RK-04 | **Nobody is selling Recordant yet.** There is no existing client base or sales channel, so we must find and convince every customer ourselves (D-117). | **H/H.** Demand is still a hypothesis (D-006), and without customers nothing else matters. The only open risk scored 9. |
| 2 | RK-42 | **One company sees another's files.** This is the worst event for a document app: client trust, a 72-hour NPC breach clock, and the senior partner's reputation. | **M/H.** Strong design (D-052, D-056), but broken access control is the most common web flaw, and AI-written code adds risk (RK-77). |
| 3 | RK-01 | **Clients don't use or pay for it.** Demand rests on the owner's observation, with no interviews (D-004, D-006). | **M/H.** Paper is real, but habits are strong (RK-79), and Drive is free (RK-02). |
| 4 | RK-68 | **We are slow and nobody notices.** There are no dates (D-123), so slippage shows only if progress per stage is checked at each review. | **H/M.** Every slip delays revenue; it doesn't damage clients. |
| 5 | RK-74 | **The build can't start until the approver says yes.** Whether the senior partner still approves after the re-plan is open (OQ-036); until then the owner decides. | **H/M.** Every month of delay is a month without building. |
| 6 | RK-72 / RK-76 | **We don't get developers full-time**: no budget, hiring takes months, or they are pulled onto other work. Either way the build slows. | **M/H.** There is no team plan or budget for now (D-123); every stage depends on developer time. |
| 7 | RK-23 | **We can't take a client because the company isn't registered with the NPC** or has no DPO. The NPC's processing time is unknown. | **M/H.** OQ-024 has been open since Round 7; it is a hard Gate B item. |
| 8 | RK-80 | **No lawyer or tax adviser has been named.** Nearly 40 questions (A1–A30, B1–B6) wait, and the addendum, claims and exit terms need them. | **H/M.** Nobody has been named since 19 October (D-027). Gate B allows proceeding with recorded accepted risks, which limits the impact. |
| 9 | RK-14 | **OCR can't read our clients' paper well enough.** Then search, the main promise, fails on receipts and phone photos. | **M/H.** There is no Filipino business-document benchmark (D-050), and the low-quality flag moved to Should (D-090). |
| 10 | RK-73 | **Everything runs through the project owner**: decisions, partner relay, the client profile, the benchmark calibration, likely on-call. | **M/H.** One person, several gates. |

**Just outside the top 10:**
- RK-86 to RK-92 (re-plan risks; their L and I stay a **Recommendation** until the first review, so they are not ranked yet);
- RK-45 and RK-39 (controls that are now our own build);
- RK-77, RK-82, RK-20, RK-62, RK-09 and RK-30.

### 4. New risks the decisions imply (RK-73 to RK-85)

No section lists these. Each follows from a decision or a stated assumption. **Recommendation** for the ID, L/I and mitigation.

| ID | Risk | Implied by | Proposed mitigation |
|---|---|---|---|
| RK-73 | **Key-person dependency on the project owner.** The owner drives discovery, relays every question to the senior partner, owns technical decisions, fills the client profile, calibrates the benchmark (D-050) and is the likely on-call person (D-087). | PROJECT-CONTEXT "People"; D-012, D-050, D-087 | Name a deputy for each gate checklist; keep trackers current; the break-glass kit (D-087) includes the owner's access path |
| RK-74 | **Senior partner approval delay.** Gate 0 needs scope, team and budget (D-089), plus the Section 01 sign-off, pending since 2026-10-18. Meeting guide 18 bundles pricing with scope, so a pricing debate can hold up the build. *Since the re-plan, dates, team plan and pricing are not planned (D-123, D-126) and who approves is open (OQ-036).* | D-089; tracker rows 01, 17, 18 | Approve scope and team first; Gate B already allows "pricing or written free-pilot terms", so pricing can follow (Q2) |
| RK-75 | *Closed (D-115).* **ERP questionnaire or repository access late.** The code review must happen in the first two weeks (RK-71). It needs both the answers (Q1–Q33) and access, and access is granted only after approval. | D-013; OQ-008, OQ-025, OQ-028 | Questionnaire answered before Gate 0; access granted the day of approval |
| RK-76 | **Developers not available full-time:** hiring lead time, ramp-up on a new framework (D-116), or diversion to other work. R20 assumed developers "fluent in Laravel, Inertia and React" who do nothing else; the stack is now Laravel for Rust. | D-089; R20 §4.1 assumptions 1 and 4 | Name the developers before the spike; ring-fence their time; track hours spent off Recordant |
| RK-77 | **AI-assisted coding quality.** Generated code may skip the company guard, query outside the search interface, or write logs outside the log writer. These are the subtle bugs the isolation suite exists for. | D-052, D-056, D-063, D-075; R20 §4.1 assumption 6 | Human review required for guard, access filter, search, log writer and pipeline code; test-first for those modules; static bans on unscoped queries (D-052) |
| RK-78 | **Philippine holiday and tax seasons.** The December season and Holy Week cut team capacity. Accounting clients are busiest from January to the 15 April annual filing. | R20 §4.1 assumption 4 | No gate or onboarding from 15 Dec to 6 Jan or in Holy Week; no accounting-firm onboarding from Jan to 15 Apr (Q5) |
| RK-79 | **Staff adoption at pilot sites.** Paper habits persist and Inbox items aren't filed. Our own company may have too little paper for a meaningful pilot (D-017 revisit condition). | D-017, D-092; R20 §5.2 "Company" | Short training; an Inbox reviewer named per pilot site; weekly Inbox-age check in the pilot measures |
| RK-80 | **Lawyer and tax adviser not engaged in time.** D-027 names no one and no budget. The claims list, the addendum, exit and backup terms (A23–A30) and paper-original defaults wait on them. | D-027, D-029, D-034; R20 C-21 | Name them before the build starts (Q2); two sessions, timed by stage rather than month (D-123) |
| RK-81 | *Closed (D-115).* **ERP-wide changes disrupt existing clients.** MFA for admins, 12-hour session limits, MySQL 8.4 behaviour changes and the morph-map migration touch every company, not only Documents users. | D-058, D-074, D-075, D-078, D-096 | Maintainer announces each change, rolls it out in stages and has a rollback plan |
| RK-82 | **Sales outrun readiness.** Whoever sells may promise Recordant to a client before Gate B, a second client before the D-057 workflow exists (D-095), or use forbidden words (D-029). | D-029, D-095 (first raised from D-002, superseded by D-115) | Second-client gate agreed in advance (Q6); gate status shared with the senior partner monthly |
| RK-83 | **Pilot feedback pulls Should items in.** The own pilot will ask for the stale-draft warning, history search or synonyms (D-090), and each pull-in delays Gate B. | D-090 revisit condition | Any promotion swaps out equal effort or moves Gate B, and the owner chooses explicitly |
| RK-84 | **Cloud owner account compromise or single holder.** The root login of the hosting account may sit with one person, on a personal email, or without MFA. | D-080, D-087; Q33; R19 bus-factor row | Root on a company address with hardware MFA; sealed copy in the break-glass kit |
| RK-85 | **No break-glass for the first external client.** During an incident with the client's admin unreachable, our staff cannot reach content. | D-095 (stated trade-off) | Accepted until the second-client gate; the incident procedure says how to reach a second client contact |

### 5. Closed, superseded and merged risks

**Verified fact** for the decision that closes each one. **Recommendation** for the merges.

| ID | Closed by | Why | Reopens if |
|---|---|---|---|
| RK-06 | D-002, D-003, then D-115 | Was "no ERP channel information"; there is no ERP channel after D-115. RK-04 reopened by D-115 | — |
| RK-07, RK-43, RK-51 | D-115 | Risks of designing against an existing ERP's code, tenancy, key types and module layout. Recordant is its own codebase with its own companies (D-116, D-124); the framework risks are RK-86 and RK-87 | A new ERP integration |
| RK-49, RK-50 | D-115, D-121 | A MySQL database shared with other apps, and its upgrade. Recordant has its own PostgreSQL database | — |
| RK-52 | D-115 | The morph-map migration touched every ERP app; Links now point to our own Contacts and Projects (D-120) | A new ERP integration |
| RK-56 | D-115, D-125 | The app no longer sits beside an ERP on another provider; hosting is chosen as a whole later | The chosen hosting splits the app across two providers |
| RK-69, RK-71 | D-115 | ERP platform work and the ERP code review no longer exist. That work is our own build (D-128; its size is RK-89), and the framework spike comes first (D-122) | — |
| RK-75, RK-81 | D-115 | No ERP questionnaire, repository access or ERP-wide changes in a standalone app | A new ERP integration |
| RK-11 | D-094 | No own mail service; scan-to-email after the pilots; upload and phone capture always work | OQ-019 copier check at the pilot client |
| RK-10 | D-094 (for the MVP) | The channel isn't built in the MVP | Scan-to-email is scheduled |
| RK-13, RK-46 | D-093 (for the MVP) | Links don't grant access in the MVP | Link-granted View is scheduled after OQ-025 |
| RK-19 | D-028 | ISO is a future goal and not blocking | An ISO programme starts during the build |
| RK-21 | D-030 | No Certified True Copy feature | "Copy issued from [Company] records" is scheduled |
| RK-32 | D-076, requirement kept by D-125 | S3-compatible multipart storage is a hosting requirement; no PH hosting. The provider is chosen later (D-125) | Philippine hosting is required (RK-58) |
| RK-34 | D-049 (for the MVP) | No cloud OCR in the MVP | The benchmark forces opt-in Azure Read |
| RK-38 | D-076, D-080 (OQ-026 answered), requirement kept by D-125 | The Log digest goes to compliance-mode locked storage, replicated to the backup account; the provider is chosen later (D-125) | Hosting changes |
| RK-16 → RK-09 | Merge | Same risk: clients discard Paper originals | — |
| RK-12 → RK-64 | Merge | Same risk: Documents costs more than it earns; RK-64 has the figures | — |

**Mitigated by design but not closed:** RK-70 (D-092) and 14 others in §2. Each keeps a trigger, because the design still has to be built and run.


## 7. Clusters reviewed together

| Cluster | Risks |
|---|---|
| Over-claiming (ISO, legal effect, the log) | RK-03, RK-20, RK-41 |
| Beta framework (re-plan) | RK-86, RK-87, RK-88 |
| Controls that are now our own build (D-128) | RK-39, RK-45, RK-63, RK-84, RK-89 |
| New markets (D-117) | RK-04, RK-91, RK-92 |
| OCR quality and speed | RK-14, RK-59 |

**Mitigations weakened by D-090** (watch their triggers; promote only by the RK-83 rule):
- the low-OCR flag (RK-14);
- Taglish synonyms (RK-48);
- infrastructure as code (RK-62);
- the database audit plugin (RK-45).

## 8. Recommendation

Review this register monthly against the build burn-down (D-106). Any promotion of a Should item swaps out equal effort or moves Gate B (RK-83).

## 9–10. Cost and Limitations

Likelihood, impact and scores are **Estimates**. Thresholds in the triggers are **Recommendations** unless a decision sets them.

## 11–12. Questions and Decisions

Grilling Round 15, Q8–Q9 and Q12(c)–(d).

## 13. Confirmed Decisions

| ID | Decision |
|---|---|
| D-106 | Register ownership and review rhythm |
| D-107 | Accepted, closed and merged risks |
| D-110 | Section 19 is the single home; RK-27 filter added; no bulk purge |
| D-115 | Standalone product: RK-04 reopened; risks that only applied inside the ERP closed (§5) |
| D-128 | Clean-up: owner roles, wording and closures in this register |

## 14. Open Questions

None specific to the register. Each Open risk names its owner and trigger.

## 15. Dependencies

Draws on every section and decision. Feeds the gate reviews (Section 17) and the roadmap (Section 21).

## 16. Sources

R22 Part A (2026-10-21), built from the risk tables in Sections 01–18 and R20 §6.

## 17. Next Steps

- [x] Register agreed (D-106, D-107)
- [ ] First monthly review after Gate 0
- [ ] Top 10 to the senior partner at Gate 0
