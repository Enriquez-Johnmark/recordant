# 0007 — Standalone app on Laravel for Rust with Inertia

**Status:** Accepted, 2026-12-09. Decisions D-115, D-116. Supersedes [0001](0001-native-module-in-shared-database.md). Database engine, hosting and the framework spike are open in Grilling Round 17 ([REPLAN-STANDALONE.md](../../REPLAN-STANDALONE.md)).

**Confirmed 2026-12-10 after the spike (D-133):** the owner chose to go on with Laravel for Rust. All six spike criteria passed on one machine ([spike report](../../../../../spike/report/SPIKE-REPORT.md)). The framework stays pinned at `=0.3.0`; MFA uses `totp-rs` and resumable upload uses the AWS SDK. The Laravel (PHP) fallback below was not taken.

## Context

The agreement with Officetul was cancelled (D-115). ADR 0001 relied on Officetul's codebase, database, login, roles and company model. None of these is available now. The project owner chose Laravel for Rust with Inertia as the stack (D-116). It is a full-stack framework written in Rust. On 2026-12-09 it was in beta (0.x), and its documentation warns of breaking changes before 1.0.

## Decision

- The DMS is its own web app with its **own codebase, database, login, users, companies and roles**.
- It is built on **Laravel for Rust** with **Inertia**. The front end is React with TypeScript, Tailwind CSS and shadcn/ui components (D-129).
- Open-source tools are still used only as components: ClamAV, OCRmyPDF/Tesseract, Gotenberg and Tika, each in its own container (D-051).
- The module boundary in ADR 0001 (`Documents\Contracts\*`, Pest architecture tests) no longer applies. Internal boundaries are set by the spike and re-recorded.
- Rules that must survive a framework change are enforced in the **database** as well as in code: composite company keys, write-once triggers, insert-only log grants and, if Round 17 Q5 agrees, row-level security.

## Consequences

**Good:**
- No dependence on Officetul's MySQL version, hosting, release cycle or maintainer (D-096 superseded).
- The database, hosting and schema are ours to choose. Company isolation can be designed in from the start, not retrofitted onto an unknown tenancy model.
- Selling standalone needs no extraction work. That was the "bad" consequence of ADR 0001.

**Bad:**
- We now build and run login, MFA, sessions, accounts and company admin ourselves (RK-89).
- The framework is beta. Breaking changes and missing features are likely (RK-86, RK-87). No PHP package (spatie, Pest, Eloquent's morph map) is available.
- Links lose their selling point, Officetul records. Their target is reopened (Round 17 Q4).
- Rust skills and compile times may slow the team (RK-88).

## Alternatives considered

- **Laravel (PHP) with Inertia React:** mature, the team's known stack, rich ecosystem. This was the fallback if the spike failed (Round 17 Q6); not taken (D-133).
- **Embed an open-source DMS (Paperless-ngx, Mayan):** still rejected for the reasons in D-010: a second permission model, licence risk, and no control over isolation and logs.
