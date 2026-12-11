# Agent skills

Instructions that coding agents load when they work on a specific area of Recordant. They follow the [Agent Skills](https://agentskills.io) format: one folder per skill, each with a `SKILL.md`.

- **Claude Code** reads them through [`.claude/skills/`](../../.claude/skills/), where each skill is a link to the folder here. There is one copy; edit it here.
- **Other agents** that read `.agents/skills/` find them directly.
- [`AGENTS.md`](../../AGENTS.md) lists them, and [`CLAUDE.md`](../../CLAUDE.md) imports it.

| Skill | Use it for |
| --- | --- |
| [`recordant-company-isolation`](recordant-company-isolation/SKILL.md) | Any change that touches company data, routes, jobs, migrations or tables. **Recordant's own.** |
| [`writing-laravel-rust-apps`](writing-laravel-rust-apps/SKILL.md) | Finding the installed framework docs, structure, handlers, style |
| [`database-and-models`](database-and-models/SKILL.md) | Queries, migrations, keys, models |
| [`validation-and-input`](validation-and-input/SKILL.md) | Input and query structs, validation |
| [`auth-and-authorization`](auth-and-authorization/SKILL.md) | Sign-in, MFA, sessions, roles, policies |
| [`queues-and-workflows`](queues-and-workflows/SKILL.md) | Jobs, the scanning worker, workflows, events, schedules |
| [`testing-laravel-rust-apps`](testing-laravel-rust-apps/SKILL.md) | Writing tests that can fail; isolation tests |
| [`inertia-frontend`](inertia-frontend/SKILL.md) | Pages, forms, props, front-end checks |
| [`upgrading-laravel-rust`](upgrading-laravel-rust/SKILL.md) | Moving to a new `laravel-rust` release |
| [`grill-me`](grill-me/SKILL.md), [`grill-with-docs`](grill-with-docs/SKILL.md), [`grilling`](grilling/SKILL.md) | Brainstorming and discussion: one decision at a time, each with a recommended answer |
| [`domain-modeling`](domain-modeling/SKILL.md) | The glossary and decision records |
| [`impeccable`](impeccable/SKILL.md) | UI and UX design: the design system, pages, critique and polish |

## Where they come from

The eight framework skills are adapted from the skills in the Laravel for Rust starter template (`laravel new --rust`), repository `laravel/rust`, commit `fbfe5334914f8dcb3808d6ca4233a80dc5bbc2a2` (2026-12-08), for `laravel-rust` 0.3. That template is © Laravel Holdings Inc. under the MIT licence; its notice is in [`LICENSE-laravel-rust-skeleton.md`](LICENSE-laravel-rust-skeleton.md). They were rewritten for this project, not copied: the template's files were reviewed first, and its helper script was replaced by our own `writing-laravel-rust-apps/scripts/docs-path.mjs`.

The discussion and design skills are third-party, copied unchanged so they can be compared with their source on update. Recordant's own conventions for them are in `AGENTS.md`.

- `grill-me`, `grill-with-docs`, `grilling` and `domain-modeling` come from Matt Pocock's skills (https://www.aihero.dev/skills), repository `mattpocock/skills`, commit `de544d8daf3a6da0c6e55fee8b0c136bef0b1b8e` (2026-12-10), © 2026 Matt Pocock under the MIT licence: [`LICENSE-mattpocock-skills.md`](LICENSE-mattpocock-skills.md). Only the Markdown files are copied, not the per-agent `agents/openai.yaml`. In Recordant the glossary is `docs/planning/GLOSSARY.md` and decisions are D-numbers in `docs/planning/DECISION-LOG.md`, not `GLOSSARY.md` at the root and `docs/adr/`.
- `impeccable` (version 4.13.8) comes from https://impeccable.style, repository `pbakaus/impeccable`, commit `bc91dceb9443dfa14e8c2f4b1e50cfeb30a8d382` (2026-12-10), under the Apache License 2.0: [`LICENSE-impeccable.md`](LICENSE-impeccable.md) and [`NOTICE-impeccable.md`](NOTICE-impeccable.md). `SKILL.md` and the `reference/` guides are copied; its `scripts/` folder (a launcher, a browser screenshot tool and hooks) is not, because we do not run unreviewed programs from a copied skill. The skill's own "Launcher unavailable" path covers this: read `PRODUCT.md` and `DESIGN.md` directly.

## What we changed, and why

Every Recordant-specific rule is marked **In Recordant:** in the skill text.

| Template advice | Recordant | Why |
| --- | --- | --- |
| Query models directly (`Post::query()`), use route model binding | Not for company tables: only `db::query!(tx, ...)` inside `tenancy::within` | Model queries and binding run outside the company guard. Tests run as a superuser and would not notice (W1.2) |
| Counting-number keys (`id: u64`) | ULID keys for company tables | No counting ids in URLs (D-075, F1.9) |
| Edit an unshipped migration, then `migrate:fresh` | Never edit a committed migration | Other machines and CI may already have run it |
| Schema builder for tables | Raw SQL files for our tables | Row-level security, policies, grants and triggers have no builder helpers |
| 403 or 404 for another tenant's record | Always 404 | Another company must not learn a record exists (D-052) |
| One guard; roles on the user | Roles on the membership (user × company); separate staff accounts | A person can hold different roles in different companies (W1.5, W1.8, W1.1) |
| Vite Plus check and its type-check script | `npm run lint` (oxlint), `npm run typecheck`, `scripts/check.sh` | Our tool choices (W0.8, Q7) |
| `version = "0.x"` and `cargo update` | Exact pin `=0.3.0`; run check-the-checks after an upgrade | Upgrades are deliberate (RK-86, `UPGRADING.md`) |
| "Comments almost never" | Comments explain why, and name the decision or work item | Reviewers trace code back to the plan |
| Testing advice | Plus: two-company tests, refusals checked by reason, proof that each test can fail, the superuser caveat | Our quality rules (`TESTING.md`, ROADMAP §13) |

## Keeping them true

- When a rule changes (a decision, a check, a tool), update the skill that states it in the same commit.
- When upgrading `laravel-rust`, compare with the template's skills at the matching release, and record the commit compared against here.
- `scripts/check-agent-skills.py` (run by `scripts/check.sh` and CI) fails when:
  - a skill's front matter is broken;
  - a Claude Code link is missing or dangling;
  - a referenced file or npm script doesn't exist;
  - the docs helper can't find the framework docs.
