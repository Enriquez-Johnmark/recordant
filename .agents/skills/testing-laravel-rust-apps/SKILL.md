---
name: testing-laravel-rust-apps
description: Writes strong, high-signal tests for Recordant with Laravel for Rust - HTTP feature tests, Inertia and database assertions, two-company isolation tests, refusals checked by reason, fakes, time travel, and proof that each test can fail. Use when adding or changing tests under tests/, or any code that needs tests.
---

# Testing Recordant

Adapted from the Laravel for Rust starter template's skill (see `../README.md`). `TESTING.md` is the full guide and wins over this summary. Read `testing.md` in the installed docs, plus the "Testing" section of `queues.md`, `mail.md`, `events.md`, `http-client.md` or `filesystem.md` when you fake that subsystem.

## What to test

- Test the application's behaviour, not the framework's. Lead with HTTP feature tests (`app.get`, `app.post`, `app.delete`), and assert the response **and** the database **and** any dispatched work.
- Test jobs directly with `app.job(...)`, and scheduled logic by calling its job or function, never through `schedule:run`.
- For every endpoint you add or change, cover:
  - a guest (redirected to `/login`);
  - **a user of another company: 404, with nothing changed** (Recordant never answers 403 across companies);
  - a same-company user without the right ability;
  - invalid input, asserting the error on the expected field;
  - the happy path, asserting the stored rows and side effects.
- **In Recordant:** anything on company data is tested with two companies and look-alike data. Assert that the other company's rows are absent, for example `.missing("items.2")` on Inertia props, plus `assert_database_missing` where it applies.
- **In Recordant:** assert that secrets are absent from props: `.missing("auth.user.password")`, `.missing("auth.user.mfa_secret")`.

## Tests run as a database superuser

A superuser skips row-level security. So:

- A query outside `tenancy::within` would pass the tests and fail (or leak) in production. Semgrep catches it before the tests run; don't work around that rule.
- To prove the database refuses something, run it as the app role, inside `tenancy::within` or after `SET LOCAL ROLE recordant_app`.
- Assert refusals by their reason with `refused(result, "violates row-level security policy")` (see `tests/tenancy.rs`). `assert!(result.is_err())` is not enough: a typo is also an error.

## Data

- `refresh_database()` is on in `src/testing.rs`. Each test runs in a rolled-back transaction on its own database copy, so never write cleanup code.
- Seed company data with `app::testing::fixtures::{company, member, document}`, and users with `fixtures::user(name, email)` (verified, password `fixtures::PASSWORD`) or `fixtures::unverified_user`. `fixtures::sign_in(&app, &user, password)` signs in through both steps for a real session; `acting_as` skips them.
- Never hard-code ids: use the returned `Ulid` or `user.id`.
- Every test needs PostgreSQL. The upload tests also need the S3-compatible server (`moto_server` on port 9000, see `README.md`); `scripts/check.sh` and CI refuse to let them skip.

## Fakes and time

- Bind every fake to a named variable (`let queue = queue::fake();`). `let _ = ...` drops it at once.
- Use `app.travel(61.minutes())` and similar, never sleep. Code must read the time through `laravel::now()` / `mfa::now()`.
- Swap container services with `app.swap(...)`.
- CI's PostgreSQL runs in Asia/Manila time, and local servers usually in UTC. For a time-sensitive database test, set the zone inside the test as `tests/time.rs` does, so it proves the same thing everywhere.

## Prove the test can fail

A test that cannot fail proves nothing. After writing one:
1. Break the code it guards: remove the filter, the policy, the check or the limit.
2. Run it and see it fail **for the reason in its name**.
3. Restore the code.

Say in your summary what you broke and what failed.

## Rules the checks enforce

- No `#[ignore]` without a written reason (`scripts/check-ignored-tests.sh`).
- Coverage floors per critical module (`scripts/check-coverage.py`). Never lower a floor to pass; write the missing test.
- `tests/schema.rs` checks the database itself. When you add a table, column or grant, update its expectations on purpose; never loosen them.

## Running

```sh
cargo test --locked                 # everything
cargo test --locked --test tenancy  # one file
scripts/check.sh                    # everything CI runs
```
