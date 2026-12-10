# 17 — Scope, Build Stages and Release Gates

## 1. Purpose

Explain **what Recordant will build and in what order**, and **what must be true before each audience gets it**. This section is the short companion to [FEATURES.md](../FEATURES.md). FEATURES.md holds every item. This section holds the reasoning, the mapping from the old MVP, the "never" list and the release gates.

## 2. Status

**Owner agreed (Round 17, D-122, D-123, D-126, D-127), 2026-12-09.** Rewritten for the standalone app (D-115).

The earlier version of this section scoped an MVP for "Officetul Documents", a module inside the Officetul ERP (Round 14, D-089 to D-098). That plan is cancelled (D-115). What still stands from it is listed in [REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md) §3.3. Research: [R20](../research/R20-mvp-scope-synthesis.md) (the old item inventory and consistency check).

## 3. Executive Summary

- **The scope is the complete product,** from zero to final, not an MVP (D-126). It is listed item by item in [FEATURES.md](../FEATURES.md).
- **It is built in 17 stages (0–16),** in a fixed order. A stage can start before the previous one ends.
- **No dates, no team plan** (D-123). The owner's words: "we will just build".
- **Gates stay fixed.** Nothing reaches an audience until its gate is met:
  - **Gate 0:** the framework spike passes, or the owner picks the fallback (D-122);
  - **Gate A:** our own company's pilot (end of Stage 7);
  - **Gate B:** the first external client (end of Stage 8);
  - **Second-client gate** (end of Stage 9, D-109).
- **Pricing is deferred** (D-126). Usage is still measured, not enforced (D-097). The first external client gets free-pilot terms in writing.
- **The "never" list still holds** (D-126, §6.2).

## 4. Business Context

The owner wants every paper-heavy organisation in the Philippines (D-117), not one segment. One product must serve law firms, accounting firms, construction, government, clinics and more. That needs the full feature set: workflow, records management, sharing, industry packs and integrations. An MVP alone would not be the product the owner wants to sell.

Building in stages keeps that safe. Stages 0–8 are the old MVP's core: the safety, isolation, integrity and backup work that every client relies on. Our own company uses the app first (D-127). Only then does an outside organisation store documents in it.

## 5. Verified Research Findings

| Finding | Source |
|---|---|
| The old MVP had 99 must-have items in 10 epics, plus 12 Should and 2 Could items. They map to Stages 0–9 and 13 (§6.2); the Officetul items are dropped | R20 §1; FEATURES.md |
| FEATURES.md lists about 200 items: about 127 in Stages 0–8 and about 76 in Stages 9–16 | FEATURES.md (count, 2026-12-09) |
| 31 conflicts and gaps were found between decisions in October 2026 and resolved or tracked; the rules behind them still apply | R20 §3 |
| Laravel for Rust is beta (0.x) and "may include breaking changes". MFA, resumable S3 upload, row-level security, triggers and separate workers were not found in its docs | [REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md) §2; OQ-034 |
| Microsoft 365 disables Basic-auth SMTP AUTH by default at the end of December 2026 (why scan-to-email waits for the copier check) | R04 |

## 6. Technical Analysis

### 6.1 Build stages *(D-123, D-126; detail in [FEATURES.md](../FEATURES.md))*

| Stage | Theme | Ends with |
|---|---|---|
| 0 | Framework spike and skeleton | Spike passes, or the owner picks the fallback (D-122). **Gate 0** |
| 1 | Accounts, companies, login and isolation | Two companies fully isolated, with tests |
| 2 | Documents, Versions, types, Folders and permissions | Documents can be created, versioned and protected |
| 3 | Capture, file pipeline, virus scanning, previews | Upload → scan → Inbox → filed → preview |
| 4 | OCR and search | Search inside every scan, only what you may see |
| 5 | Activity log and integrity | Tamper-evident log and fixity checks |
| 6 | Contacts, Projects and Links | Documents connected to clients and projects |
| 7 | Admin, export, backup and operations | **Gate A: own-company pilot** |
| 8 | First-client readiness | **Gate B: first external client** |
| 9 | Support access and conveniences | **Second-client gate** (D-109) |
| 10 | Workflow | Approvals, reminders, document requests, scan-to-email |
| 11 | Records management and evidence | Retention, legal hold, disposal, evidence pack |
| 12 | Sharing and client portal | Share links and external users |
| 13 | Industry packs | One pack per paper-heavy segment (D-117) |
| 14 | Intelligence and signing | AI extraction, auto-filing, e-signatures |
| 15 | Platform and growth | API, integrations, mobile app, self-sign-up, billing, SSO |
| 16 | Scale and enterprise | Bigger search, own keys, government hosting options |

Some rules apply in every stage (FEATURES.md "Built into every stage"):
- the isolation suite runs on every release, and a person reviews guard, search, log, pipeline and access code (D-052, RK-77);
- client Documents serve only that client (D-033);
- the claims policy (D-029).

Items marked **New** in FEATURES.md are a **Recommendation**. Each is confirmed when its stage starts.

### 6.2 Where the old MVP items went *(D-126)*

| Old label | Old content | Now |
|---|---|---|
| **Must, own pilot** | Epics E1–E10 | Stages 0–7. Guard and isolation suite → Stage 1; Documents and Folders → Stage 2; capture and file pipeline → Stage 3; search and OCR → Stage 4; log and integrity → Stage 5; Links → Stage 6 (now to Contacts and Projects, D-120); admin, export, backup and ops → Stage 7 |
| **Must, first client** | Digest, fixity, locked backups, first drill, MFA for admins, exit test, company privacy tasks | Stage 8 (some parts built in Stages 5 and 7) |
| **Should** (D-090, D-093, D-095) | Stale-draft warning, Related documents, history and Trash search, Taglish synonyms, low-OCR flag, PDF/A copy, export button, link-granted View, Support-access workflow | Stage 9 |
| **Should** (D-094) | Scan-to-email | Stage 10 (F10.5), after the copier check (OQ-019) |
| **Could** | Accounting-firm pack | Stage 13 (F13.1) |
| **Next release** | Approval chains, reminders, document requests | Stage 10 |
| | Retention, legal hold, disposal log, certified deletion, data-subject tools, evidence pack, time-stamps, database audit | Stage 11 |
| | Share links, client portal | Stage 12 |
| **Later** | Law and construction packs (D-025) | Stage 13 |
| | AI extraction, e-signatures, more OCR engines, password unlock, per-user suggestions, "Copy issued from [Company] records" | Stage 14 |
| | Range filters on custom fields | Stage 9 (F9.10) |
| | Search engine on triggers, separate OCR server, per-company keys, Philippine hosting | Stage 16 |
| **Dropped** (D-115, D-120) | Officetul platform work (D-096), MySQL 8.4 upgrade (D-074, D-078), ERP questionnaire and code review (D-013), the Officetul record contract, the "Expenses without an invoice or receipt" report (D-072) | Gone. MFA, sessions, database users and the Security log are now our own build (Stages 0, 1, 5; D-128) |

**Placed on 2026-12-09** (from R20 §2.2 "Later"):
- a sandboxed in-browser PDF viewer, a second scan engine, content disarm, stronger sandboxing, Inbox rescans, archive unpacking and SIEM export: F16.8 (Sections 06, 12);
- signature status display and the Supreme Court verification link: F14.13 (Section 10);
- a watch-folder agent or browser scanning, only if a paying client insists: F15.11 (D-015);
- a per-company copy-back tool, a third backup copy and cheaper replication at about 1 TB: F16.9 (R19, D-080).

**Never (by decision).** These hold for the whole product, not only the first release (D-126):
- supplying or maintaining scanners (D-016);
- advising clients to destroy paper originals (D-008);
- a "Certified True Copy" feature (D-030);
- SMS codes for MFA (D-058);
- AGPL tools such as Ghostscript and MuPDF (D-051);
- sending files to VirusTotal (D-047);
- check-out locking (D-039);
- automatic purge (D-041);
- cloud OCR without the company opting in; AWS Textract at all (D-049).

**Not planned, but not ruled out:** per-Document permissions. Folders alone grant access (D-053, ADR 0006), revisited if pilots need per-Document exceptions.

### 6.3 Timeline and effort *(D-123)*

There is **no timeline and no team plan** (D-123). Stages are built in order, one after another, with overlap where it helps.

The earlier figures (about 8 months to our own pilot with two developers, 65–98 developer-weeks; R20 §4, D-089) were for the Officetul module. **They no longer apply.** The scope has changed both ways:
- **added:** login, MFA, accounts, companies, user admin, Contacts and Projects, and Stages 9–16;
- **removed:** Officetul platform work, the code review, the MySQL upgrade and the record contract.

D-123 is revisited if a client or investor needs a date.

### 6.4 Release gates *(R20 §5, rewritten for the standalone app)*

The project owner signs off each gate until OQ-036 says otherwise.

**Gate 0 — before the build (end of Stage 0):**
- the framework spike passes all six criteria in D-122, **or** the owner picks the fallback: Laravel (PHP) with the same Inertia React pages (D-122);
- the spike report records pass or fail per criterion (F0.9);
- the framework version is pinned (F0.8).

**Gate A — own-company pilot (end of Stage 7):**
- *Technical:*
  - Stages 0–7 are built;
  - the isolation suite is green, and one manual two-company check is done (D-052, D-127);
  - only our company is switched on in the live app (D-127);
  - hosting is chosen and meets the D-125 requirements (F7.13);
  - the processing server is isolated (D-051, D-099);
  - point-in-time restore and Original-file versioning are on (D-073, D-081);
  - alerts go to the named on-call person and backup (D-087);
  - Inbox visibility is enforced (D-092).
- *Company:*
  - our company handles enough paper for a real pilot (D-017);
  - staff know the pilot is internal, so no client-facing claims yet (D-029).
- *Not required yet:* the company privacy tasks (D-032), the OCR benchmark (D-050), the search test (D-068) and the first restore drill (D-085).

**Gate B — first external client (end of Stage 8):**
- *Technical:*
  - Stage 8 is built, and blocking bugs from our own pilot are fixed (D-017);
  - the isolation suite is green, and a second manual two-company check is done (D-052);
  - the chain, digest and verification are running; only then may we say "tamper-evident for changes after upload" (D-029, D-061);
  - fixity checks are running (D-031);
  - locked backups are in place in a second region (D-080);
  - the purge ledger and restore marker work (D-084);
  - the first restore drill is done, with a written record (D-085);
  - MFA is required for admins and our staff (D-058);
  - the interim support policy is in place (D-095);
  - the exit runbook has been tested on our own company (D-083).
- *Testing:* the OCR benchmark (D-050) and the search and leak test (D-068) pass.
- *Legal and privacy* (D-032):
  - NPC registration and a named DPO (OQ-024);
  - the data processing addendum, with 24-hour breach notice, is signed with the client;
  - the sub-processor list is published;
  - the incident procedure is written;
  - the lawyer has reviewed the claims list and the addendum (D-029), or the open items are recorded as accepted risks.
- *Client and product:*
  - the client meets D-127: paper-heavy, not a law firm until lawyer item A13 is answered, a named admin, onboarded outside the holiday and tax seasons;
  - free-pilot terms are agreed in writing (pricing deferred, D-126);
  - the final brand is chosen (D-118, OQ-033).

**Second-client gate (end of Stage 9, D-109):**
- the Support-access workflow with break-glass is built and tested (D-057, F9.1);
- the second quarterly restore drill is done (D-085);
- the first client has run 6 weeks with no open blocking bug;
- the risk register has been reviewed (D-106);
- whoever sells agrees in writing not to promise an earlier start (D-109 names the senior partner; see OQ-036).

**After the second-client gate,** no new gate is decided. **Recommendation:** an industry pack is offered to a segment only after its research and review (FEATURES.md Stage 13 "Before it ships"; RK-91, RK-92).

## 7. Alternatives and Trade-offs

| Question | Options | Choice |
|---|---|---|
| Scope | MVP first, then decide / **complete product, built in stages** | Complete product (D-126): the owner wants one product for every paper-heavy segment |
| Timeline | Estimate dates / **no dates** | No dates (D-123); the gates, not a calendar, protect clients |
| Order | Features clients see first / **safety first** | Safety first: the guard-first order of D-104 is kept in FEATURES.md, because isolation, integrity and backups are hard to add later |
| Pilot environment | Separate staging copy / **live app, only our company on** | Live app (D-127): real conditions, with the isolation checks first |
| Support for client 1 | Full workflow / **screen-share only** | Screen-share (D-095); the workflow comes before client 2 |

## 8. Recommendation

- Start Stage 0 now and write the spike report against the six D-122 criteria.
- **Recommendation:** place the five unplaced "Later" items (§6.2) in FEATURES.md, or drop them explicitly.
- **Recommendation:** keep a simple per-stage checklist in FEATURES.md (done / in progress), since there is no calendar to track.

## 9. Cost and Operational Implications

- **Developer time:** not estimated (D-123).
- **Company tasks** (not developer time) run alongside the build: NPC registration and DPO, the data processing addendum, the incident procedure, lawyer and tax sessions, and research before some industry packs. See Section 21.
- **Running costs** are in [Section 18](18-cost-estimates-and-operating-model.md). Pricing is deferred (D-126).

## 10. Risks and Limitations

Full detail in [Section 19](19-risk-register.md).

| ID | Risk | Mitigation |
|---|---|---|
| RK-86, RK-87 | **The beta framework breaks, or lacks a capability** | Spike first, with written criteria; pin the version; fallback to Laravel (PHP) (D-122) |
| RK-89 | **Wider scope we now own** (login, accounts, Contacts, billing) | Invite-only accounts first (D-124); self-sign-up and billing in Stage 15 |
| RK-68 | **The build drifts with no dates to show it** | Gates stay fixed; track progress per stage (§8) |
| RK-83 | **Pilot feedback pulls Stage 9+ items in before Gate B** | Promote only by explicit owner choice; gates don't move |
| RK-82 | **Sales outrun readiness** | Gates (§6.4); claims policy (D-029); D-109 in writing |
| RK-91, RK-92 | **Government, health and finance need more** than the general product | Their packs ship only after research and review |
| RK-70 | A confidential scan is seen in a shared Inbox | Inbox visibility (D-092) |

RK-69, RK-71 and RK-72 were about Officetul platform work, the code review and funding two developers. They don't fit the standalone plan. Section 19 owns their status.

## 11–12. Questions and Decisions

Grilling Round 17, Q6, Q7, Q10, Q11 ([REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md) §4–§5).

## 13. Confirmed Decisions

| ID | Decision |
|---|---|
| D-122 | Framework spike first, six pass criteria; fallback Laravel (PHP), chosen by the owner |
| D-123 | No timeline or team plan; build stage by stage (supersedes the dates in D-005 and D-089) |
| D-124 | Invite-only accounts at first; several companies per user |
| D-126 | Pricing deferred; the scope is the complete product in FEATURES.md; the "never" list holds |
| D-127 | Own pilot first on the live app; first-client criteria (amends D-108) |
| D-090 | Conveniences moved out of the first release (now Stage 9) |
| D-092 | Inbox visibility: capturer and Inbox reviewers; rejected items deleted after 30 days |
| D-093 | Folders alone grant access; link-granted View comes later (now Stage 9) |
| D-094 | No own mail service; scan-to-email after the copier check (now Stage 10) |
| D-095 | First client: no staff access to content |
| D-097 | Usage measured and shown, not enforced |
| D-098 | Housekeeping fixes |
| D-109 | Second-client gate |

D-089 (two developers, about 8 months) and D-096 (Officetul platform work) no longer apply (D-123, D-115). D-091 is reworded by D-127.

## 14. Open Questions

- **OQ-036:** does anyone besides the project owner still sign off the gates?
- **OQ-034:** does the framework support what the spike tests? Answered by the spike.
- **OQ-024:** NPC registration and DPO. Lawyer and tax sessions (D-027).
- **OQ-033:** trademark and domain checks for the final brand.
- **OQ-019:** the pilot client's copier check, for scan-to-email.

## 15. Dependencies

Depends on D-115 to D-128 and the earlier decisions that still stand ([REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md) §3.3). [FEATURES.md](../FEATURES.md) is the item list. Feeds [Section 19](19-risk-register.md) (risks), [Section 20](20-architecture-proposal.md) (architecture) and [Section 21](21-implementation-roadmap.md) (roadmap).

## 16. Sources

[R20](../research/R20-mvp-scope-synthesis.md) (internal synthesis, 2026-10-21; its effort figures were for the Officetul module), R04, [FEATURES.md](../FEATURES.md) and [REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md) (2026-12-09).

## 17. Next Steps

- [x] Scope agreed as the complete product (D-126)
- [x] Gates rewritten for the standalone app
- [ ] Stage 0: framework spike and report (Gate 0)
- [ ] Place or drop the unplaced "Later" items (§6.2)
