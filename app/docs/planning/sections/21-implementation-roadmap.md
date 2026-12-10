# 21 — Implementation Roadmap

## 1. Purpose

Lay out **in what order Recordant is built** and **what must be true to move on**: the stages, their entry and exit criteria, the dependencies between them, the release gates, and the company, legal and research tasks that run alongside. There are **no dates** (D-123).

## 2. Status

**Owner agreed (Round 17, D-122, D-123, D-127), 2026-12-09.** Rewritten for the standalone app (D-115).

**Gate 0 passed, 2026-12-10:** the spike passed and the owner chose to go on with Laravel for Rust (D-133). The fallback below was not needed. The detailed work items, including the quality and verification track, are in [ROADMAP.md](../ROADMAP.md).

The earlier roadmap (Round 15, D-104, D-105, D-108, D-109) planned the Officetul module month by month with two developers. Its dates, its Officetul platform work, its code review and its MySQL upgrade no longer apply (D-115, D-123). What carries over:
- the guard-first build order of D-104, now the stage order in [FEATURES.md](../FEATURES.md);
- the long-lead company tasks of D-105, without the ERP questionnaire (D-128);
- the second-client gate (D-109);
- the first-client criteria, as amended by D-127.

Source: [R22](../research/R22-risk-register-and-roadmap.md) Part B (the earlier plan), [FEATURES.md](../FEATURES.md), [Section 17](17-mvp-scope-and-prioritisation.md).

## 3. Executive Summary

- **Build stage by stage, no dates** (D-123). The order is fixed in [FEATURES.md](../FEATURES.md): Stages 0–16.
- **Stage 0 first:** a framework spike with six pass criteria (D-122). If it fails, the owner picks the fallback: Laravel (PHP) with the same Inertia React pages (§10).
- **Four gates:**
  - **Gate 0:** spike passed or fallback chosen;
  - **Gate A:** our own company's pilot, after Stage 7;
  - **Gate B:** the first external client, after Stage 8;
  - **Second-client gate**, after Stage 9 (D-109).
- **Company and legal tasks start now,** because they take time outside our control (D-105): NPC registration and a DPO, a lawyer and a tax adviser, the data processing addendum (§8).
- **Research before some packs:** government (RK-91), health and finance (RK-92), and law firms (lawyer item A13) (§9).
- **First external client** (D-127): a paper-heavy organisation, not a law firm until A13 is answered, with a named admin, onboarded outside the holiday and tax seasons.

## 4–10. Plan

### 4. Assumptions

| # | Assumption | Label |
|---|---|---|
| 1 | No dates and no team plan. Progress is tracked by stage and gate, not by month (D-123) | Verified fact (decision) |
| 2 | A stage may start before the previous one ends; a gate never moves (FEATURES.md) | Verified fact (decision) |
| 3 | The spike takes 2–3 weeks (D-122) | Estimate (in the decision) |
| 4 | The earlier estimates (about 8 months to the own pilot, 65–98 developer-weeks; R20 §4, D-089) were for the Officetul module and no longer apply | Verified fact |
| 5 | Company and legal tasks have unknown lead times (NPC processing, finding a lawyer), so they start before the build needs them (D-105, RK-23, RK-80) | Working assumption |

### 5. Dependency flowchart

Solid arrows: the next stage needs the earlier one. Dotted arrows: a company, legal or research task that must be done first. No dates.

```mermaid
flowchart TD
    S0["Stage 0<br/>Framework spike and skeleton"] --> G0{{"Gate 0<br/>spike passes or fallback chosen"}}
    G0 --> S1["Stage 1<br/>Accounts, companies, login, isolation"]
    S1 --> S2["Stage 2<br/>Documents, Versions, Folders, permissions"]
    S2 --> S3["Stage 3<br/>Capture, pipeline, scanning, previews"]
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
    G2 --> S11["Stage 11<br/>Records management, evidence"]
    S10 --> S12["Stage 12<br/>Sharing, client portal"]
    S11 --> S12
    S10 --> S13["Stage 13<br/>Industry packs"]
    S11 --> S13
    S13 --> S14["Stage 14<br/>Intelligence, signing"]
    S12 --> S15["Stage 15<br/>Platform, growth"]
    S14 --> S15
    S15 --> S16["Stage 16<br/>Scale, enterprise"]

    H["Hosting chosen (D-125)"] -.-> GA
    L["NPC and DPO; addendum; lawyer review (D-032)"] -.-> GB
    B["Final brand (D-118)"] -.-> GB
    T["Lawyer and tax answers (D-027)"] -.-> S11
    R1["Government research (RK-91)"] -.-> S13
    R2["Health and finance research (RK-92)"] -.-> S13
    R3["Lawyer A13 (law firms)"] -.-> S13
    P["Pricing reopened (D-126)"] -.-> S15
```

The arrows after the second-client gate are a **Recommendation** drawn from the items' own dependencies (for example, portal requests F12.3 need document requests F10.3). FEATURES.md fixes the order of Stages 10–16; the owner may overlap them.

### 6. Stages: entry and exit criteria

Exit criteria come from FEATURES.md "Ends with". Entry criteria are a **Recommendation** unless a decision is named.

| Stage | Entry | Exit |
|---|---|---|
| **0** Spike and skeleton | Now | All six D-122 criteria pass, or the owner picks the fallback; spike report written (F0.9); version pinned (F0.8). **Gate 0: passed 2026-12-10, go on (D-133)** |
| **1** Accounts and isolation | Gate 0 | Two companies fully isolated, with tests; fail-closed guard and row-level security on every company table (D-052, D-121); isolation suite blocks releases (F1.14) |
| **2** Documents and Folders | Stage 1 guard merged: every later table is born behind it (D-104 rule) | Documents can be created, versioned and protected; Folder access and "no hints" tested (D-053, D-056) |
| **3** Capture and pipeline | Stage 2 model; processing server available for the workers (D-099) | Upload → quarantine → scan → Inbox → filed → preview, for one company, with the suite green |
| **4** OCR and search | Stage 3 pipeline (OCR text is a Derived file); Stage 2 access rules (search filters by access, D-056) | Search inside every scan, only what the user may see; search measurements recorded (F4.20) |
| **5** Activity log and integrity | Stage 2 model. **Recommendation:** build the log writer and insert-only user (F5.1, F5.2, F5.6) during Stage 2, because downloads in Stage 3 must be refused if the log entry can't be written (F5.5) | Tamper-evident log: chain, daily digest, nightly verification, fixity checks |
| **6** Contacts, Projects, Links | Stage 2 model and access rules | Documents linked to Contacts and Projects; attaching from their pages files directly (D-113, D-120) |
| **7** Admin, export, backup, ops | Stages 1–6; hosting chosen (D-125) | **Gate A** met (§7) |
| **8** First-client readiness | Gate A; our own pilot running | Own pilot report (F8.7); **Gate B** met (§7) |
| **9** Support access, conveniences | Gate B | **Second-client gate** met (§7) |
| **10** Workflow | Second-client gate. Scan-to-email (F10.5) waits for the client's copier check (OQ-019, D-094) | Approvals, reminders, document requests, scan-to-email working |
| **11** Records management | Second-client gate; lawyer and tax answers on retention (D-027; A11, A23–A27, OQ-029) | Retention, legal hold, disposal log, data-subject tools, evidence pack |
| **12** Sharing and portal | Stage 10 document requests (F12.3 needs F10.3). **Recommendation:** also Stage 11, so outside users arrive after retention and legal hold | Share links and external users, each open logged |
| **13** Industry packs | Each pack: its research and review done (§9; FEATURES.md "Before it ships"). The quality pack (F13.12) needs approvals (F10.1) | One pack per segment (D-117), each shipped only after its research |
| **14** Intelligence and signing | E-signatures: legal research (F14.9). "Copy issued from [Company] records": lawyer approves the wording (D-030). AI extraction is metered (F14.1) | AI extraction, auto-filing, e-signatures |
| **15** Platform and growth | Billing (F15.7) waits for pricing (D-126) | API, integrations, mobile app, self-sign-up, billing, SSO |
| **16** Scale and enterprise | Each item on its own trigger: the D-064 search trigger, OCR backlog (D-077), a contract needing own keys (D-059), government hosting research (RK-91) | Bigger search, own keys, government hosting options |

**Built into every stage** (FEATURES.md): the isolation suite on every release; human review of guard, search, log, pipeline and access code (RK-77); accessibility and browser support.

### 7. Gates

The full gate checklists are in [Section 17 §6.4](17-mvp-scope-and-prioritisation.md). The project owner signs off each gate until OQ-036 says otherwise.

| Gate | After | Key criteria |
|---|---|---|
| **Gate 0** | Stage 0 | The spike passes all six D-122 criteria, or the owner picks the fallback (D-122) |
| **Gate A** | Stage 7 | Stages 0–7 built; isolation suite green and a manual two-company check (D-052, D-127); only our company switched on; hosting chosen and meeting D-125; processing server isolated; restore point and versioning on; alerts to the named on-call people (D-087); Inbox visibility (D-092); enough paper in our company (D-017) |
| **Own pilot exit** | 2–4 weeks of use (D-017) | No open blocking bug; pilot report: usage, event volume, ops hours, OCR backlog, Inbox age (F8.7); Stage 9+ items requested are decided by the owner (RK-83) |
| **Gate B** | Stage 8 | Technical (chain, digest, fixity, locked backups, purge ledger, first drill, MFA for admins, interim support policy, exit runbook tested); testing (D-050 benchmark, D-068 search and leak test); legal and privacy (D-032, lawyer review or recorded accepted risks); client meets D-127; free-pilot terms in writing (D-126); final brand chosen (D-118) |
| **First client stable** | 6 weeks live | No open blocking bug; no isolation or log-chain alert *(Recommendation)* |
| **Second-client gate** | Stage 9 | Support-access workflow with break-glass built and tested (D-057); second quarterly drill; first client 6 weeks stable; risk register reviewed; written promise not to start a second client earlier (D-109) |

### 8. Company and legal tasks alongside the build

These are not developer work. They start now because their lead times are unknown (D-105). "Needed by" is a stage or gate, not a date.

| Task | Who | Needed by | From |
|---|---|---|---|
| Check whether the company is NPC-registered; register as a processor; name a DPO | Owner | Gate B. Start now: NPC processing time is unknown (RK-23) | D-032, D-105, OQ-024 |
| Name a Philippine lawyer and tax adviser, with a budget | Owner (OQ-036) | Session 1 | D-027, D-105, RK-80 |
| **Session 1:** claims A1–A6, privacy A7–A12, A22; tax B1–B6 | Lawyer, tax adviser | Claims list and addendum draft; Gate B | D-027, D-034 |
| **Session 2:** A17–A30 (log retention, backups, exit, restore), addendum review | Lawyer | Exit runbook test, drill record and addendum exit terms; Gate B | D-027, D-105 |
| **Recommendation:** ask A13 (law firms and cloud hosting) in one of the sessions | Lawyer | Any law-firm client; law pack (F13.2) | D-127 |
| Data processing addendum with 24-hour breach notice; published sub-processor list; written incident procedure; tabletop exercise | Owner, lawyer, on-call | Gate B. The sub-processor list and backup region need hosting chosen (D-125, OQ-030) | D-032, D-087 |
| Lawyer review of the claims list, or open items recorded as accepted risks | Lawyer, owner | Gate B | D-029 |
| Choose hosting that meets the requirements; settle the backup region | Owner, developers | Gate A | D-125, OQ-030 |
| Name the on-call person and backup; prepare the runbook and break-glass kit | Owner | Gate A | D-087 |
| Gather the OCR benchmark page set (240 pages, no client documents); owner calibration session | Owner and staff | Gate B | D-050 |
| Trademark (IPOPHL) and domain checks; final brand | Owner | Gate B | D-118, OQ-033 |
| Choose the first external client by D-127; agree free-pilot terms in writing | Owner | Gate B | D-126, D-127 |
| Copier check at the first client | Owner (at the client) | Scan-to-email (Stage 10) | D-094, OQ-019 |
| **Recommendation:** a lawyer reads the cancelled Officetul agreement | Owner, lawyer | Before we contact former Officetul clients | OQ-032, RK-90 |
| **Recommendation:** fill in the client document profile for the first client's segment | Owner | Benchmark page mix; client shortlist | D-012 |

The ERP questionnaire is retired (D-128). There is no code review or repository access to wait for.

### 9. Research before industry packs

A pack ships only after its research. Packs touching law, health or government also need professional review (FEATURES.md Stage 13). No client from these segments is onboarded before its research (RK-91, RK-92, D-127).

| Research | Blocks | From |
|---|---|---|
| **Government:** procurement rules, records law (RA 9470, National Archives disposition schedules), audit, and hosting or data-residency expectations | Government pack (F13.4), government retention schedules (F11.8), government hosting (F16.4), and any government client | RK-91, OQ-037 |
| **Health and finance:** sensitive personal information; health-records rules; BSP, CDA, SEC, AMLA and Insurance Commission rules; HR and labour retention | Packs F13.5 (health), F13.8 (finance), F13.9 (insurance), F13.10 (HR), and any client in those segments | RK-92, OQ-038, OQ-022 |
| **Law firms:** client confidences and cloud hosting (CPRA s.27–28), client-file retention (lawyer A13, OQ-010, OQ-022) | Law pack (F13.2) and any law-firm client | D-127, RK-26 |
| **Accounting:** scanned books of accounts and purchase invoices (OQ-009, OQ-021) | Accounting pack (F13.1) | D-024 |
| **Construction:** PCAB, warranty and retention terms (OQ-023) | Construction pack (F13.3) | D-025 |
| Other segments (schools, customs, pharmacies, travel) | Their packs | FEATURES.md Stage 13 |

**Recommendation:** start the government and health research early, during Stages 1–8, because those segments are the hardest to enter and may also change hosting (F16.4).

### 10. If the spike fails

The spike tests six capabilities before any real build (D-122):
1. resumable multipart upload to quarantine storage;
2. a queue worker on a separate server with its own settings;
3. Inertia React pages with the Inbox filing panel;
4. authenticator-app MFA and 60-minute idle sessions;
5. PostgreSQL row-level security, triggers and an insert-only log user in migrations;
6. a two-company isolation test in the parallel test suite.

**If it passes:** pin the framework version (F0.8). Upgrade one release at a time, with the full test suite. Go to Stage 1.

**If it fails:** the owner decides whether to go on or to fall back (F0.9). The fallback is **Laravel (PHP) with the same Inertia React pages** (D-122). Then:
- Stage 0 is repeated on Laravel (PHP) against the same six criteria. *(Recommendation)*
- What carries over *(Working assumption)*: the React pages, the PostgreSQL design (D-121), the rules enforced in the database (company keys, triggers, row-level security, database users; ADR 0007), and the test cases.
- What is redone: the server code.
- The stage order and the gates do not change.

**After the spike,** the framework can still break or stall (RK-86). D-116 is revisited if a breaking release blocks the build. The rules enforced in the database and in tests survive a framework change.

## 11–12. Questions and Decisions

Grilling Round 17, Q6, Q7, Q11 ([REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md) §4–§5). Earlier: Grilling Round 15, Q6, Q7, Q10, Q11.

## 13. Confirmed Decisions

| ID | Decision |
|---|---|
| D-122 | Framework spike first, six pass criteria; fallback Laravel (PHP) |
| D-123 | No timeline or team plan; build stage by stage in FEATURES.md order |
| D-125 | Hosting deferred; chosen before the own-company pilot |
| D-126 | Scope is the complete product; pricing deferred |
| D-127 | Own pilot first; first external client criteria (amends D-108) |
| D-104 | Guard-first build order (kept in the stage order; its month targets no longer apply) |
| D-105 | Long-lead company tasks start now (without the ERP questionnaire, D-128; its month deadlines no longer apply) |
| D-109 | Second-client gate |

D-089 (two developers, about 8 months) no longer applies (D-123).

## 14. Open Questions

- **OQ-034:** does the framework support what the spike tests? Answered by Stage 0.
- **OQ-036:** does anyone besides the owner sign off the gates?
- **OQ-024:** NPC registration and DPO. Lawyer and tax adviser not yet named (D-027).
- **OQ-030:** backup region, with hosting (D-125).
- **OQ-037, OQ-038:** government, health and finance research.
- **OQ-019:** the first client's copier check, for scan-to-email.

## 15. Dependencies

Depends on [FEATURES.md](../FEATURES.md) (stages), [Section 17](17-mvp-scope-and-prioritisation.md) (gates) and [Section 19](19-risk-register.md) (risks). Feeds the Phase 13 handoff: specification, tickets and the coding-agent implementation prompt.

## 16. Sources

[R22](../research/R22-risk-register-and-roadmap.md) Part B (2026-10-21, written for the Officetul module), [R20](../research/R20-mvp-scope-synthesis.md) §5, [FEATURES.md](../FEATURES.md) and [REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md) (2026-12-09), the [legal and tax question list](../questionnaires/legal-and-tax-questions.md).

## 17. Next Steps

- [x] Dateless roadmap agreed (D-123)
- [ ] Stage 0: run the spike and write the report (Gate 0)
- [ ] Start the company tasks: NPC and DPO check, name the lawyer and tax adviser (D-105)
- [ ] Choose hosting before Gate A (D-125)
- [ ] Start government and health research (RK-91, RK-92)
