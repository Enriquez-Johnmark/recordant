# DMS Discovery Workspace

Research, decisions, and planning for a possible Document Management System (DMS) for Philippine SMEs.

> **December 2026:** the DMS is now **Recordant** (D-132; first called Masinop, D-118), a **standalone app** built on Laravel for Rust with Inertia and PostgreSQL (D-115, D-116, D-121). It is no longer an Officetul module. The complete feature list, from zero to final, is in [FEATURES.md](planning/FEATURES.md).

**This workspace holds no application code.** No implementation starts until the research, requirements, major architecture decisions, and MVP scope are approved by the project owner and the senior partner. See [MASTER-PLAN.md](planning/MASTER-PLAN.md) for the approval gates.

## Start here

| If you want to… | Read |
|---|---|
| See every feature we will build, zero to final | [FEATURES.md](planning/FEATURES.md) |
| Understand what we're doing and in what order | [MASTER-PLAN.md](planning/MASTER-PLAN.md) |
| See what we know, assume, and don't know | [PROJECT-CONTEXT.md](planning/PROJECT-CONTEXT.md) |
| See which section is being discussed now | [DISCUSSION-TRACKER.md](planning/DISCUSSION-TRACKER.md) |
| See what has been decided | [DECISION-LOG.md](planning/DECISION-LOG.md) |
| Check what a word means (Document, Version, Official version…) | [GLOSSARY.md](planning/GLOSSARY.md) |
| See what is still unanswered | [OPEN-QUESTIONS.md](planning/OPEN-QUESTIONS.md) |
| Find research notes | [RESEARCH-INDEX.md](planning/RESEARCH-INDEX.md) |
| Check a citation | [sources/SOURCE-REGISTER.md](planning/sources/SOURCE-REGISTER.md) |
| See what changed when the DMS became standalone (Dec 2026) | [REPLAN-STANDALONE.md](planning/REPLAN-STANDALONE.md) |
| See what the app looks like | [design/](planning/design/README.md) (six MVP screen sketches) |
| Read the old partner meeting guides (archived) | [meeting-guides/](planning/meeting-guides/) |

## Folder layout

```text
document-management-system/   (repository root)
├── README.md               ← this file
├── MASTER-PLAN.md          ← phases, gates, working method
├── FEATURES.md             ← every feature, zero to final, in build stages (D-126)
├── REPLAN-STANDALONE.md    ← standalone re-plan (D-115 to D-128): impact and Round 17
├── PROJECT-CONTEXT.md      ← known / assumed / unknown / must-not-assume
├── GLOSSARY.md             ← agreed vocabulary (domain-modeling skill)
├── DISCUSSION-TRACKER.md   ← status of every section
├── DECISION-LOG.md         ← confirmed decisions only
├── OPEN-QUESTIONS.md       ← unanswered questions, with owner
├── RESEARCH-INDEX.md       ← list of research notes
├── research/               ← raw research notes (R01, R02, …), cited
├── sources/                ← source register (one row per source)
├── sections/               ← one research & decision document per section
├── meeting-guides/         ← partner meeting guides (archived after D-115)
├── questionnaires/         ← for the lawyer, tax adviser and project owner (ERP questionnaire retired)
├── appendices/             ← matrices, traceability (created when needed)
├── docs/adr/               ← architecture decision records (D-110a)
├── design/                 ← MVP screen sketches
└── spike/                  ← framework spike app and report (D-122, D-129)
```

Change from the suggested structure: a `research/` folder was added for raw research notes, so section documents can summarise findings and link to them instead of repeating them. Appendices are created only when they first have real content.

## Statement labels

Every important statement carries one label:

- **Verified fact**: supported by a cited, reliable source.
- **Working assumption**: accepted for now, not yet verified.
- **Estimate**: a calculation or projection from stated assumptions.
- **Recommendation**: a proposed course of action, not yet approved.
- **Partner decision required**: needs an authorised stakeholder's choice.
- **Open question**: not enough information to conclude.
- **Out of scope**: explicitly excluded from the current phase.
