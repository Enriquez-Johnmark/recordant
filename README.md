# Recordant

**Recordant** is a document management system for Philippine organisations that run on paper: accounting firms, law firms, construction, government offices, clinics, schools and other paper-heavy offices. It turns scans and files into organised, searchable, access-controlled records with a full activity log. Recordant Memory adds a second layer: it remembers what documents say and when each thing was true.

This repository holds the application (`app/`), with the plan in `app/docs/planning/` and the record of the framework spike in `app/docs/spike/`. The product name was chosen in D-132; it replaced the working name Masinop (D-118). Recordant is a **standalone product** (D-115). It is not an Officetul module.

| | |
|---|---|
| **Stack** | Laravel for Rust (`laravel-rust =0.3.0`), Inertia with React 19 and TypeScript, Tailwind CSS 4, shadcn/ui, PostgreSQL 16 (D-116, D-121, D-129) |
| **Where we are** | **Gate 0 passed:** the framework spike passes all six criteria and the owner chose to go on with Laravel for Rust (D-133). The spike code is now the production app in `app/`. W0.8 is done except staging, which waits for a host (CT-08). Stage 1 has started: W1.2 (the fail-closed company guard), W1.11 (the isolation suite and route sweep) and W1.12 (time handling) are done. Every push runs CI: 62 Rust tests and 5 front-end unit tests, schema and privilege checks, coverage floors, linting, CodeQL, Semgrep and dependency checks, and each check is proven able to fail ([ROADMAP.md §13](app/docs/planning/ROADMAP.md#13-quality-and-verification-track), [app/TESTING.md](app/TESTING.md)) |
| **Scope** | 221 features in 17 stages, from zero to final ([FEATURES.md](app/docs/planning/FEATURES.md), D-126) |
| **Work plan** | 159 work items with acceptance criteria, gates and dependencies ([ROADMAP.md](app/docs/planning/ROADMAP.md)) |
| **Dates** | None. Progress is tracked by stage and gate (D-123) |

## Start here

| If you want to… | Read |
|---|---|
| See the work items, gates and what to build next | [planning/ROADMAP.md](app/docs/planning/ROADMAP.md) |
| See every feature Recordant will have, zero to final | [planning/FEATURES.md](app/docs/planning/FEATURES.md) |
| See the framework spike results | [spike/report/SPIKE-REPORT.md](app/docs/spike/report/SPIKE-REPORT.md) |
| Run and test the app | [app/README.md](app/README.md) |
| See how we test and verify before anything ships | [ROADMAP.md §13](app/docs/planning/ROADMAP.md#13-quality-and-verification-track), the [CI workflow](.github/workflows/ci.yml) and [app/scripts/check.sh](app/scripts/check.sh) |
| See what has been decided | [planning/DECISION-LOG.md](app/docs/planning/DECISION-LOG.md) |
| See what is still unanswered | [planning/OPEN-QUESTIONS.md](app/docs/planning/OPEN-QUESTIONS.md) |
| Understand the architecture | [planning/sections/20-architecture-proposal.md](app/docs/planning/sections/20-architecture-proposal.md) and [planning/docs/adr/](app/docs/planning/docs/adr/) |
| Understand Recordant Memory | [ADR 0009](app/docs/planning/docs/adr/0009-document-memory-built-into-recordant.md) and [FEATURES.md, Stage 14](app/docs/planning/FEATURES.md#recordant-memory-the-kronomind-design-built-in-rust) |
| Check what a word means (Document, Version, Official version, Fact…) | [planning/GLOSSARY.md](app/docs/planning/GLOSSARY.md) |
| See what we know, assume and don't know | [planning/PROJECT-CONTEXT.md](app/docs/planning/PROJECT-CONTEXT.md) |
| See the phases and approval gates of the planning work | [planning/MASTER-PLAN.md](app/docs/planning/MASTER-PLAN.md) |
| See which section is being discussed | [planning/DISCUSSION-TRACKER.md](app/docs/planning/DISCUSSION-TRACKER.md) |
| See what changed when the product became standalone | [planning/REPLAN-STANDALONE.md](app/docs/planning/REPLAN-STANDALONE.md) |
| See the screen sketches | [planning/design/](app/docs/planning/design/README.md) |
| Find research notes or check a citation | [planning/RESEARCH-INDEX.md](app/docs/planning/RESEARCH-INDEX.md), [planning/sources/SOURCE-REGISTER.md](app/docs/planning/sources/SOURCE-REGISTER.md) |

## Folder layout

```text
recordant/                      (repository root)
├── README.md                   ← this file
├── CLAUDE.md                   ← instructions for Claude Code (imports app/AGENTS.md)
├── .github/                    ← CI, CodeQL and check-the-checks workflows; CODEOWNERS
├── .semgrep/                   ← our Semgrep rules
├── .claude/skills/             ← links to the agent skills in app/.agents/skills/
└── app/                        ← the application, in the Laravel for Rust layout
    ├── Cargo.toml, build.rs    ← the Rust crate (lib `app`, binary `recordant`)
    ├── package.json, vite.config.ts, tsconfig.json ← the front end
    ├── src/                    ← Rust code: routes, handlers, middleware, models, jobs, console, the company guard
    ├── resources/              ← Inertia React pages, components, styles and the root view
    ├── database/               ← migrations, their SQL, and provision.sql
    ├── tests/                  ← Rust feature and database tests
    ├── public/, storage/       ← served assets; files the app writes (ignored by Git)
    ├── scripts/                ← check.sh and the checks it runs
    ├── README.md, TESTING.md, UPGRADING.md, AGENTS.md
    ├── .agents/skills/         ← agent skills (D-134)
    └── docs/                   ← not part of the framework's layout; our documents
        ├── planning/           ← every plan, decision and research document
        │   ├── ROADMAP.md              ← work items, gates, dependencies and status
        │   ├── FEATURES.md             ← every feature, zero to final, in 17 build stages (D-126)
        │   ├── DECISION-LOG.md         ← confirmed decisions (D-001 onward)
        │   ├── OPEN-QUESTIONS.md       ← unanswered questions, with owner
        │   ├── MASTER-PLAN.md          ← planning phases, gates and working method
        │   ├── PROJECT-CONTEXT.md      ← known / assumed / unknown / must-not-assume
        │   ├── GLOSSARY.md             ← agreed vocabulary
        │   ├── DISCUSSION-TRACKER.md   ← status of every section
        │   ├── REPLAN-STANDALONE.md    ← the standalone re-plan (D-115 to D-128)
        │   ├── RESEARCH-INDEX.md       ← list of research notes
        │   ├── sections/               ← one research and decision document per topic (01–21)
        │   ├── research/               ← raw research notes (R01–R22), cited
        │   ├── docs/adr/               ← architecture decision records (0001–0009)
        │   ├── appendices/             ← document-type catalogue, file-format matrix, ISO mapping
        │   ├── design/                 ← screen sketches
        │   ├── questionnaires/         ← for the lawyer, tax adviser and client profile
        │   ├── meeting-guides/         ← partner meeting guides (archived after D-115)
        │   └── sources/                ← source register (one row per source)
        └── spike/              ← framework spike record (D-122): README and report with screenshots
```

## How the plan is organised

1. **[FEATURES.md](app/docs/planning/FEATURES.md)** says *what* Recordant does: every feature, its stage and the decisions behind it.
2. **[ROADMAP.md](app/docs/planning/ROADMAP.md)** says *how the work is cut and tracked*: work items, acceptance criteria, dependencies, gates, company and legal tasks, research tasks and owner decisions.
3. **[DECISION-LOG.md](app/docs/planning/DECISION-LOG.md)** records every decision (D-numbers). Other documents cite decisions instead of repeating them.
4. **Sections, research notes and ADRs** hold the reasoning and the sources.

The gates are fixed: Gate 0 (framework decision), Gate A (our own company's pilot), Gate B (first external client) and the second-client gate. Nothing ships to an audience until its gate is met.

## Statement labels

Every important statement in the planning documents carries one label:

- **Verified fact**: supported by a cited, reliable source.
- **Working assumption**: accepted for now, not yet verified.
- **Estimate**: a calculation or projection from stated assumptions.
- **Recommendation**: a proposed course of action, not yet approved.
- **Partner decision required**: needs an authorised stakeholder's choice.
- **Open question**: not enough information to conclude.
- **Out of scope**: explicitly excluded from the current phase.
