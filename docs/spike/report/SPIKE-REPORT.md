# Framework spike report (D-122)

**Date:** 2026-12-09
**Stack:** Laravel for Rust 0.3.0 (pinned `=0.3.0`), Rust 1.100, Inertia 3.11 with React 19 and TypeScript, Tailwind CSS 4.3, shadcn/ui (D-129), PostgreSQL 16.
**Code:** as tested, at commit [`95f43b1`](https://github.com/Enriquez-Johnmark/recordant/tree/95f43b14f42145c731781681a7bb2d48f1843330/spike/recordant). It became the production skeleton in `app/` and now lives at the [repository root](../../../README.md) (D-136); how to run it: [README.md](../../../README.md#run-it).

## Summary

The six criteria pass on one development machine. 28 automated tests pass and a browser check runs the whole flow. Two framework gaps were filled with standard Rust crates:
- **MFA:** the framework has none, so `totp-rs` was used.
- **Resumable multipart upload:** the framework's storage layer signs only single-request uploads, so the AWS SDK was called directly.

Nothing needed a workaround inside the framework.

Two criteria were proven only in part: the separate worker and the storage key separation (criteria 1 and 2). They ran as separate processes on one machine, against a local S3 test server that does not check keys. They must be repeated on real infrastructure before Gate A. See [Not proven yet](#not-proven-yet).

**Decision (2026-12-10):** the owner chose to go on with Laravel for Rust (D-133). Gate 0 is passed.

**Recommendation (as written before the decision):** go on with Laravel for Rust, pinned at 0.3.0, and do the two follow-ups below first in Stage 1. The decision is the owner's (F0.9). The fallback is still Laravel (PHP) with the same Inertia React pages; nearly all of `resources/js` would carry over.

## Results by criterion

| # | Criterion (D-122) | Result | Evidence |
|---|---|---|---|
| 1 | Resumable multipart upload direct to quarantine storage | **Pass (local)** | The browser sends parts straight to the quarantine bucket through 15-minute signed URLs. In the browser check, part 3 of 3 was dropped; storage held parts 1–2; choosing the file again sent only part 3. The server completes from storage's own part list, not the browser's. `tests/uploads.rs`, `tests/browser/inbox-flow.cjs` |
| 2 | Queue worker on a separate server with its own environment | **Pass in part** | The worker is a separate `queue:work` process started from its own `.env.worker`. The web process's settings have no documents-bucket keys, so it cannot write checked files (tested). The two talk only through the database queue. It was not run on a second server, and both used the same database user. |
| 3 | Inertia React pages, including the Inbox filing panel | **Pass** | Inbox list with states (uploading, security check, ready, rejected), live refresh during the check, filing panel beside the list. After filing, the next ready item is selected (D-112). `tests/inbox.rs`, screenshots below |
| 4 | Login with authenticator-app MFA and 60-minute idle sessions | **Pass** | Password, then a TOTP code. First sign-in enrols with a QR code. Each code works once. The pending step expires after 5 minutes. Attempts are rate-limited. The secret is stored encrypted. No remember-me, and the session ends after 60 idle minutes (tested with time travel). `tests/auth.rs` |
| 5 | PostgreSQL row-level security, triggers and an insert-only log database user, in migrations | **Pass** | Forced row-level security on every company table. Write-once triggers on file versions and the log. An unprivileged app role that can only read and insert logs. A purge role that alone may delete (D-101). All created by migrations. `database/sql/0002_tenancy.sql` |
| 6 | Two-company isolation test in the parallel test suite | **Pass** | 9 tests: each company sees only its own rows; reading by id, writing into or moving rows to the other company fail; nothing is visible with no company set; a version cannot point at another company's document; the app role has no superuser or bypass rights. Each test gets its own database copy and they run in parallel. `tests/tenancy.rs` |

Each refusal in criterion 6 was also checked by hand in `psql` to confirm the right guard caused it: the row-level security policy, missing grants, or the write-once trigger.

## What the framework gave us, and what it didn't

| Need | Framework 0.3.0 | What the spike did |
|---|---|---|
| Starter app (`laravel new --rust`) | Exists, but its template repository could not be reached from this environment | Rebuilt the skeleton by hand from the crate's bundled docs; it compiled first time |
| Sessions, login, password hashing, rate limits, CSRF | Built in | Used as is |
| MFA or passkeys | **None** | `totp-rs` 6.0 (RFC 6238), about 200 lines (`src/mfa.rs` and the two-step handlers) |
| Resumable S3 upload | Single signed upload URL only | AWS SDK multipart (`aws-sdk-s3`, the same version and TLS stack the framework already uses) |
| Row-level security, triggers, roles | No schema helpers, but raw SQL in migrations works | One SQL file run by a migration |
| Per-transaction settings (`SET LOCAL`) | Works: transactions and savepoints behave as documented | `tenancy::within` |
| Queues and workers | Built in (database queue, `queue:work`, retries, queues by name) | Used as is |
| Inertia | Built in (v3 protocol, shared props, validation errors, flash, history encryption) | Used as is |
| Testing | Strong: per-test database copies, parallel runs, time travel, Inertia and database assertions | Used as is |

## Not proven yet

Do these early in Stage 1, before Gate A:

1. **Worker on its own server** (criterion 2, D-099). The worker needs its own database login with only the rights it needs, on a machine with no web secrets.
2. **Real bucket permissions** (criteria 1 and 2). moto accepts any key, so the test proved the web process *has* no documents keys, not that storage would *refuse* them. Repeat on the chosen S3-compatible storage, with one key per bucket and role. Check CORS there as well.
3. **Production database login.** Done in W1.2: roles come from `app/database/provision.sql`, the app logs in as `recordant_app`, and `db:check-login` refuses any other login.
   - In development, the app connects as the database owner and drops to `recordant_app` inside each transaction.
   - Production must connect as a login role that is `recordant_app` itself, so nothing can switch back to a stronger role.
   - Roles should be created by provisioning, not by migrations.
4. **Large files.** The browser check used 12 MB. Try 1 GB (F3.1) on a slow connection.
5. **Antivirus and OCR.** These are not part of the spike. The scan job has the slot for ClamAV between hashing and the copy (F3.3, Stage 2).
6. **Recovery codes and admin reset for MFA** (Stage 1).

## Risks seen

- **Release churn (RK-86).** The framework moved from 0.1.3 to 0.3.0 in about a week. The version is pinned exactly; upgrades are deliberate and run the full suite (F0.8).
- **Gap-filling crates (RK-87).** MFA and multipart depend on `totp-rs` and the AWS SDK, both mature and widely used. If the framework later adds its own, switch deliberately.
- **Pace (RK-88).** The spike was quick. The first compile took under 2 minutes; later builds take seconds. The test suite runs in under 3 seconds. Compiler errors were few and clear.

## Screenshots

Taken by the browser check, against a running web server, a separate worker and local storage.

| | |
|---|---|
| Upload paused after a dropped connection | ![Upload paused](upload-paused.png) |
| Inbox with ready and rejected items | ![Inbox](inbox-ready.png) |
| Filing panel | ![Filing panel](filing-panel.png) |
| After filing: the next item is selected | ![After filing](after-filing.png) |
