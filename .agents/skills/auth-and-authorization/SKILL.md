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
- **In Recordant:** sign-in is two steps for everyone (D-144): password, then a passkey (`src/passkeys.rs`) or an authenticator code (`src/mfa.rs`), with recovery codes (`src/recovery.rs`) as the way back in. The second step is reachable only after the password step, and it expires. Changes to a person's second steps need a password re-entry, and the last way in cannot be removed. There is never an SMS option.
- **In Recordant:** wrong passwords and codes go through `src/lockout.rs` (W1.3): 5 a minute per address and IP address, 100 an hour per IP address, and 10 in 15 minutes lock the address for 15 minutes; all keyed by the lower-cased address, never by whether it has an account; a password reset lifts the lock. Every new auth endpoint (invitations, password re-entry) gets a limit and a lockout test.
- **In Recordant:** a form that sets a password validates it with `#[validate(bail, required, password, confirmed, GoodPassword)]` (`src/passwords.rs`): 12 to 64 characters, not common, not the email name or the app's name, not in a breach (Pwned Passwords range API, faked in tests with `client::fake()`). No composition rules, no forced changes.
- **In Recordant:** company routes sit behind `RequireVerifiedEmail` (W1.3); the first link is sent when the person finishes signing in. Password reset is the framework's `Passwords<User>` (`src/http/handlers/passwords.rs`): one-time, 60 minutes, and it does not sign in.
- **In Recordant:** messages never reveal whether an email address has an account (W1.3): sign-in, the link request, the reset form and the lock read the same for both, and `tests/passwords.rs` and `tests/lockout.rs` check it.
- **In Recordant:** sessions end after 60 idle minutes and 12 hours in total (W1.7). Read the time with `laravel::now()` / `mfa::now()` so tests can travel in time.

## Authorization

- Authentication is not authorization, and validation is not authorization: check permissions explicitly on every protected action.
- **In Recordant:** another company's record is **404**, never 403 (D-052). Company isolation itself is enforced by the company guard and row-level security; see `recordant-company-isolation`.
- **In Recordant:** roles belong to a membership (user × company), not to the user: one person can be an admin in one company and a viewer in another (W1.8). A role is a company's own row in `roles` with a list of abilities: `use`, `download`, `export`, `admin`, `inbox_review` (D-054, D-092). New companies get the presets Admin, Staff and Viewer, and a General Folder (W2.7), from `add_presets()`.
- **In Recordant:** check abilities through the one function in `src/abilities.rs`. A handler gets its company from `abilities::require(&session, user.id, Ability::Use)` (or the ability the action needs), which answers 403 when the role lacks it; never call `tenancy::current_company` (Semgrep: `recordant.company-only-through-abilities`). A job or a function that already has the company uses `abilities::of` / `abilities::in_company`, then `.require(...)`. Pages get `auth.can` to leave out buttons the person may not use.
- **In Recordant:** change roles only through `src/roles.rs` (`change_member_role`, `change_abilities`): admins only, logged with old and new values in the same transaction, and a company always keeps an admin.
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
