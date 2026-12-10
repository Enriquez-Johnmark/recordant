# Master Plan

**Guiding principle:** build the right product before building the product.

> **Re-plan (2026-12-09).** The Officetul agreement is cancelled. The DMS is now **Recordant**, a standalone app (D-115, D-132; first called Masinop, D-118), built on **Laravel for Rust with Inertia and PostgreSQL** (D-116, D-121). Round 17 was answered (D-117 to D-128). The build scope is the complete product in [FEATURES.md](FEATURES.md) (D-126). There are no dates (D-123), and pricing and hosting are deferred (D-125, D-126).

**Destination:** an owner-approved discovery package (problem, customer, scope, legal position, architecture, costs, risks, roadmap; ISO certification is a future goal owned by the senior partner, D-028) that is mature enough to hand to implementation. Only then is a coding-agent implementation prompt written.

## Working method

1. **One major section at a time.** Each section produces two outputs: a research and decision document (`sections/`) and a short meeting guide (`meeting-guides/`).
2. **Research before recommending.** Facts are gathered by research agents against primary sources and saved in `research/`. Each claim is cited and labelled (see [README](../../../README.md#statement-labels)).
3. **Decisions go through grilling.** Every decision that needs the owner or partner uses the `grilling` skill: numbered rounds, each question with a recommended answer worded so "yes" accepts it. Facts are looked up, never asked.
4. **Silence is not approval.** A decision enters [DECISION-LOG.md](DECISION-LOG.md) only when the owner or partner confirms it.
5. **Gates.** A phase closes only when its exit condition is met or the project owner explicitly waives it.

## Installed skills and where they are used

Inspected 2026-10-18 (mattpocock-skills plugin v1.3.1, installed via AI Hero).

| Skill | Who can invoke | Use in this project |
|---|---|---|
| `grilling` | Claude | Every decision round with the owner/partner. Mandatory (owner's global rule). |
| `research` | Claude | Background research agents → cited notes in `research/`. |
| `domain-modeling` | Claude | From Phase 6 (lifecycle): glossary terms (document, revision, file…) and ADRs. |
| `prototype` | Claude | Optional, Phases 6–8: throwaway state-model or UI sketch to react to. |
| `codebase-design`, `tdd` | Claude | Implementation only (after Phase 13). Not used during discovery. |
| `wayfinder` | **Owner only** | Optional: could turn this plan into a decision-ticket map. Needs an issue tracker (`/setup-matt-pocock-skills`). |
| `to-questionnaire` | **Owner only** | Useful for an async questionnaire to the senior partner or interviewees. |
| `to-spec`, `to-tickets` | **Owner only** | Phase 13 handoff: spec and tracer-bullet tickets. |
| `grill-me`, `handoff` | **Owner only** | `grill-me` = start grilling yourself; `handoff` = context handover between sessions. |

"Owner only" skills are marked `disable-model-invocation`: Claude cannot start them. The owner types `/<skill-name>` to run them.

## Phases and gates

| # | Phase | Main outputs | Exit condition | Status |
|---|---|---|---|---|
| 0 | Setup and workflow | This workspace, skills inventory, tracking files | Workflow, scope, and decision process documented | **Done (pending owner review)** |
| 1 | Business problem and opportunity | Section 01 | Partner agrees on the problem statement and target-customer hypothesis, or names the evidence needed to decide | **Re-decided:** every paper-heavy organisation (D-117); senior partner role open (OQ-036) |
| 2 | Market and competitors *(re-scoped)* | Section 02, competitor appendix | ERP-embedded document apps understood; module pricing approach proposed | **Re-scoped:** standalone DMS alternatives (Section 02) |
| 3 | Philippine SME workflows *(re-scoped)* | Section 03, from desk research + client document profile | Prioritised document types and Officetul record links for the MVP | **Owner agreed (D-023 to D-027)** |
| 4 | ISO certification objectives | Section 04, ISO mapping | Certification-support objectives and gaps documented | **Drafted. ISO is a future goal; senior partner decides; not blocking (D-028)** |
| 5 | Legal, authenticity, records governance | Sections 10–11 | Legal assumptions, required controls, questions for a lawyer recorded | **Owner agreed (D-029 to D-034); professional review pending** |
| 6 | Lifecycle, versioning, approvals | Sections 05, 08 | Lifecycle rules agreed | **Owner agreed (D-035 to D-043)** |
| 7 | Files, upload security, OCR | Sections 06, 07, 12; file-format matrix | File-processing requirements documented | **Owner agreed (D-044 to D-051); OCR benchmark pending** |
| 8 | Security, audit, isolation | Sections 09, 12 | Critical controls and audit objectives agreed | **Owner agreed (D-052 to D-063)** |
| 9 | Database, search, storage, ERP | Sections 13, 16 | Data and integration decisions approved | **Re-decided:** PostgreSQL (D-121); Links to Contacts and Projects (D-120) |
| 10 | Infrastructure, cost, backup, DR | Sections 14, 15, 18 | Operating model is financially and operationally realistic | **Deferred:** hosting and pricing (D-125, D-126); backup design stands |
| 11 | MVP scope | Section 17 | Partner approves scope and release boundaries | **Re-decided:** complete scope in FEATURES.md (D-126); accounts (D-124); pilot (D-127) |
| 12 | Architecture and roadmap | Sections 19–21, ADRs | Requirements and architecture mature enough to plan implementation | **Re-decided:** ADRs 0007–0008; dateless roadmap (Sections 20–21) |
| R | Standalone re-plan | [REPLAN-STANDALONE.md](REPLAN-STANDALONE.md), Round 17, rewritten Sections 01, 02, 13, 14, 16–18, 20, 21, framework spike | Round 17 answered; reopened sections agreed; the spike passes, or the owner chooses the fallback | **Round 17 answered (D-117 to D-128); sections rewritten 2026-12-09. Spike built 2026-12-09: six criteria pass on one machine ([report](../../../spike/report/SPIKE-REPORT.md)).** Next: the owner decides go or fallback (F0.9); then repeat criteria 1–2 on real infrastructure early in Stage 1 |
| 13 | Implementation handoff | Spec, tickets, test plan, coding prompt | All prior gates, including the re-plan, closed or explicitly waived | Not started |

The order follows dependencies: who the customer is (1–3) decides which workflows, laws, and standards matter (4–5), which decide the document model (6), which decides the technical design (7–10) and scope (11–13). Any change to the order is recorded in [DISCUSSION-TRACKER.md](DISCUSSION-TRACKER.md) with its reason.

## Ground rules

- No application code until Phase 13, unless the owner explicitly waives the gates. The framework spike (D-122) is throwaway proof code and is allowed as the first Phase 13 step.
- No dependence on Officetul: its code, database, login, name or clients (D-115; Round 17 Q2).
- The stack is Laravel for Rust with Inertia (D-116). It is beta, so it is proven by a spike before the build (Round 17 Q6).
- PostgreSQL, with row-level security as a second isolation layer (D-121).
- No timeline estimates (D-123). Pricing and hosting are deferred (D-125, D-126), but the hosting requirements stand.
- Prefer a modular monolith and the fewest moving parts that meet confirmed requirements.
- Never claim that the DMS makes anyone ISO-certified or legally compliant.
- Legal conclusions are research, not legal advice. Items needing a Philippine lawyer are flagged.
