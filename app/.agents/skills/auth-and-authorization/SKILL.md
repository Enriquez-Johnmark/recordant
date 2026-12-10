---
name: auth-and-authorization
description: Implements Recordant's sign-in, MFA, sessions, rate limits, policies and permission checks with Laravel for Rust. Use when working on login, MFA, logout, protected routes, roles and abilities, policies, email verification, password resets or the staff console.
---

# Authentication and authorization in Recordant

Adapted from the Laravel for Rust starter template's skill (see `../README.md`). Read `authentication.md`, `authorization.md`, `passwords.md`, `verification.md` and `rate-limiting.md` in the installed docs. The Stage 1 work items in `docs/planning/ROADMAP.md` (W1.1–W1.10) say what each part must do.

## Authentication

- `User` derives `Authenticatable` and is wired to the session guard in `src/app.rs`.
- `password`, `remember_token` and `mfa_secret` carry `#[serde(skip)]`. `tests/inbox.rs` checks that they never reach Inertia props. Any new secret column gets the same, and a test.
- Mark auth pages with `#[laravel::auth::page(...)]` only for pages the app has.
- Take the signed-in user as `Authenticated<User>`. Protect route groups with the `Authenticate` middleware; never hand-roll session checks.
- **In Recordant:** sign-in is two steps: password, then an authenticator code (`src/mfa.rs`, D-058). The code step is reachable only after the password step, and the code expires. There is never an SMS option.
- **In Recordant:** sign-in and code attempts are rate limited per normalised (lower-cased) email. Every new auth endpoint (reset, verification, invitations, password re-entry) gets a limit and a lockout test.
- **In Recordant:** messages never reveal whether an email address has an account (W1.3).
- **In Recordant:** sessions end after 60 idle minutes and 12 hours in total (W1.7). Read the time with `laravel::now()` / `mfa::now()` so tests can travel in time.

## Authorization

- Authentication is not authorization, and validation is not authorization: check permissions explicitly on every protected action.
- **In Recordant:** another company's record is **404**, never 403 (D-052). Company isolation itself is enforced by the company guard and row-level security; see `recordant-company-isolation`.
- **In Recordant:** roles belong to a membership (user × company), not to the user: one person can be an admin in one company and a viewer in another (W1.5, W1.8). Check abilities against the current company's membership, through one checking function used by pages, jobs and API routes alike.
- **In Recordant:** our staff are not company users. The staff console (W1.1) has separate accounts that always need MFA and never see document content.
- Policies are `#[policy] impl XPolicy` blocks beside the model. Return `bool`, or `Access` when a denial needs a message. Check with `user.authorize(XPolicy::update, &x).await?`.
- Dangerous actions (permanent delete, access changes, export, support access) need a recent password re-entry (W1.9).

## Tests

For every protected endpoint, test:
- a guest (redirected to `/login`);
- a user of another company (404);
- a user of the same company without the ability (403, or 404 where existence must stay hidden);
- invalid input;
- the happy path.

Time-based rules (expiry, lockout, idle limits) are tested with `app.travel(...)`.
