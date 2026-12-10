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

---

