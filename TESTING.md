# How we test Recordant

This is the working guide for Recordant's tests. The rules come from [ROADMAP.md §13](docs/planning/ROADMAP.md#13-quality-and-verification-track) (Q2) and §2 rules 14–17. The tools are the ones **Laravel for Rust 0.3.0** gives us. Its own guide is `docs/testing.md` in the `laravel-rust` crate.

A test is only worth having if it fails when the behaviour breaks. Every rule below serves that.

## 1. Rules

1. **Every change comes with tests.** A pull request or push that changes behaviour without a test is not done (§12, definition of done).
2. **A bug fix starts with a failing test.** Write the test, watch it fail for the reason in the bug report, then fix the code (§2 rule 15).
3. **Test the refusal, not only the success.** For every permission, guard or validation, one test proves that the allowed case works and one proves that the refused case is refused. A guard tested only on the happy path is not tested.
4. **Assert what must not be there.** Pages must not carry secrets or another company's data: use `.missing(...)` on Inertia props and `assert_database_missing` for rows.
5. **Nothing skips silently.** A test that cannot run fails. Upload tests need an S3 server; with `REQUIRE_STORAGE=1` (CI and `scripts/check.sh`) a missing server is a failure. `#[ignore]` needs a written reason, and CI checks it (§2 rule 16).
6. **No sleeps, no real clock.** Move time with `app.travel(...)`. Code reads time with `laravel::now()` (or `mfa::now()`, which wraps it), never `SystemTime::now()`, so tests can control it.
7. **No fixed IDs.** IDs keep counting across tests because rollbacks do not reset sequences. Use the IDs the code returns.
8. **Each test stands alone.** It creates the rows it needs, in the test, so a reader sees what it relies on. No test depends on another test's rows or order.
9. **The database enforces the rules, and the tests prove it.** Company isolation, write-once tables and role limits are tested at the database level, as the restricted role, not only through HTTP (§2 rule 17).
10. **Test names say the behaviour.** `a_company_cannot_write_into_another_company`, not `test_insert_2`.

## 2. The tools

### Test functions

Integration tests live in `tests/`. Each test is marked `#[laravel::test]`:

```rust
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_inbox_needs_sign_in(app: Application) -> laravel::Result<()> {
    app.get("/inbox").await.assert_redirect_to("/login");
    Ok(())
}
```

- A test that takes `app: Application` gets a fresh application of its own: its own services, clock and database copy. Tests run in parallel and do not affect each other.
- Name it `_app` when the test only needs to run inside the application (for example, to call `tenancy::within` or `laravel::config()`).
- A test with no parameters is a plain unit test and boots nothing.
- Tests may be `async` and return `laravel::Result<()>` so `?` works.

### Test configuration

`src/testing.rs` builds the test application with `for_testing(env!("CARGO_MANIFEST_DIR"))`:

- It reads `.env` (or `.env.testing` if that file exists); shell variables win.
- It sets fast, in-memory settings: sessions, cache, queue (`sync`, so queued jobs run during the test), mail and SMS to the log, 4 bcrypt rounds, `SESSION_LIFETIME=60` (the idle timeout under test).
- `.refresh_database()` gives each test its own migrated database copy (see §2 Database).

A test that needs different settings names its own builder: `#[laravel::test(app = app_with_x)]`, where `app_with_x` starts from `app::testing::configure()` and chains `with_env(...)`.

### HTTP requests

`app.get(...)`, `app.post(...)` and the other verbs send a request through the full middleware, routing and error handling, without a network port. Useful parts:

| Tool | Use |
|---|---|
| `.form([...])`, `.json(...)` | Send input |
| `.acting_as(&user)` | Send as a signed-in user |
| `.with_cookies_from(&response)` | Carry the session from an earlier response (two-step sign-in) |
| `assert_ok`, `assert_forbidden`, `assert_not_found`, … | Status |
| `assert_redirect_to("/login")` | Redirects |
| `assert_invalid([...])` | Validation errors on named fields |
| `assert_authenticated_as(&user)`, `assert_guest()` | Who is signed in after the request |
| `assert_see`, `assert_json_path` | Content |
| `assert_error::<E>()`, `assert_reported::<E>()`, `assert_nothing_reported()` | Errors by type, not by HTML text |

### Inertia pages

From `tests/inbox.rs`, where a second company with three items of its own exists in the same test:

```rust
app.get("/inbox")
    .acting_as(&alice)
    .await
    .assert_inertia()
    .component("Inbox")
    .equals("company", "acme")
    .equals("waiting", 2)
    .equals("items.0.filename", "scan_0.pdf")
    .missing("items.2")
    .missing("auth.user.password")
    .missing("auth.user.mfa_secret");
```

`.has(...)` checks that a prop exists and `.prop(...)` returns its value for further checks. Every page test checks the component name and the props the page needs, and uses `.missing(...)` for anything secret (password hashes, MFA secrets, storage keys) or belonging to another company.

### Database

`refresh_database` gives each test a numbered copy of the database built from the migrations. The test runs in a transaction that is never committed, so its rows disappear when it ends. The copies are kept between runs and rebuilt when application code or a migration changes; `touch src/app.rs` forces a rebuild.

Assertions:

| Assertion | Checks |
|---|---|
| `app.assert_database_has(table, json!({...}))` | A row has all these values |
| `app.assert_database_missing(table, json!({...}))` | No row has all these values |
| `app.assert_database_count(table, n)` / `assert_database_empty(table)` | Row count |
| `app.assert_model_exists(&m)` / `assert_model_missing(&m)` | A model's row is there or gone |

`timestamptz` values are written as PostgreSQL prints them: `2026-10-23 12:00:00+00`.

Things to know:

- **The test connection is a superuser in CI** (the PostgreSQL service user). Superusers ignore row-level security. Isolation tests must therefore run their queries inside `tenancy::within(company, ...)`, which sets the company and drops to the restricted `recordant_app` role, exactly as the application does. A query outside it proves nothing about isolation.
- **A superuser also hides ownership bugs.** Code that works only because its owner skips row-level security passes every test. `scripts/check-managed-postgres.sh` runs the migrations as an ordinary user, as on managed PostgreSQL, and checks isolation and the sign-in lookup there. It found that the sign-in lookup returned nothing under an ordinary owner (fixed in migration `2026_12_10_000000`). It sets up roles with `database/provision.sql` exactly as production will, and connects as `recordant_app`, so it also proves what the app's own login can and cannot do. It runs in CI before the tests, on a new server, and in `scripts/check.sh`.
- **CI's database runs in Manila time, local ones usually in UTC.** A test that passes on one and fails on the other has a time-zone bug. To try the Manila case locally: `ALTER SYSTEM SET timezone = 'Asia/Manila'` and `SELECT pg_reload_conf()` as a superuser, then reset it afterwards.
- **Company tables fail closed.** Outside `tenancy::within` no company is set, and any query that touches a company row fails with "no company is set for this transaction" (migration `2026_12_11_000001`). A test that expects an empty list where it should expect that error is testing the wrong thing.
- **Refusals must fail for the right reason.** Use `refused(result, "reason")` (in `tests/tenancy.rs`), not `assert!(result.is_err())`: any error, even a typo in the SQL, would satisfy the second.
- **Rows are not visible to other processes.** A worker started outside the test cannot see them. Jobs are tested by running them in the test (the queue is `sync`); the separate-worker path is covered by the browser check.
- **Migrations must be safe to run in parallel on an empty server.** Each CI run starts with a new PostgreSQL server, and the test copies migrate at the same time. Cluster-wide objects such as roles must be created in a way that tolerates a parallel run (see `database/sql/0002_tenancy.sql`). The first CI run found this bug.

### Fakes

Code that talks to the outside world is faked in tests. Each fake is a guard that stays active until dropped, so bind it to a name:

```rust
let mail = mail::fake();
// ... act ...
// mail assertions
```

Fakes are available for mail, queue, storage, HTTP client, events, notifications, processes, SMS, feature flags and broadcasting. Our own services (OCR, virus scan, payment) get a `fake()` constructor and are put in with `app.swap(Service::fake())`, or `app.swap_as(...)` for a trait. Swap before the request that uses the service.

A fake proves our side of the contract. It does not prove the real service behaves the same way, so every outside service also has a test against the real thing (or a faithful local copy, such as the S3 server in CI) before Gate A (D-133).

### Time

`app.travel(61.minutes())`, `app.travel_to(time)`, `app.freeze_time()`, `app.freeze_second()` and `app.travel_back()` move the test application's own clock. Expiry, idle timeouts, retention periods and authenticator codes are all tested this way. Example: the idle-timeout test signs in, travels 59 minutes (still signed in), then 61 more (sent to sign-in).

### Without a request

`app.resolve::<T>().await` returns the same service the handlers get, for testing it directly. `app.command("name --flag")` runs a console command and checks its exit status and output (`assert_successful`, `assert_output_contains`, `assert_error_output_contains`).

## 3. What each kind of change needs

| Change | Tests it needs |
|---|---|
| Route or handler | A line in `ROUTES` in `tests/isolation.rs` saying how the sweep covers it and which ability it needs (the build fails without one); the handler finds its company with `abilities::require` (Semgrep enforces it); feature test through `app.get/post`: signed out, wrong user or company (refused), a role without the ability (403), right user (allowed), bad input (`assert_invalid`) |
| Role or ability rule | The ability matrix in `tests/abilities.rs`; a change of who may do what is a role change (`src/roles.rs`): admins only, logged with old and new values |
| Inertia page | `assert_inertia`: component, required props, `.missing(...)` for secrets and other companies' data |
| Table, policy, trigger or grant | Database test inside `tenancy::within`: the allowed write works, the forbidden one fails, and the other company sees nothing |
| Anything with a company | Two companies in the test; prove each sees only its own |
| Time-based rule | `app.travel` just before and just after the limit |
| Job | Run the job in the test; assert the rows and stored files; test the failure path |
| Outside service | Fake or swapped service in the test; a real-infrastructure test before Gate A |
| Console command | `app.command(...)` with exit status and output |
| Front end | Strict type check, lint (`npm run lint`: hooks, accessibility, no `any`) and build; unit tests for logic in `lib/` with Node's test runner (`npm test`, next to the code as `*.test.ts`); the browser test in CI as it arrives (Q7) |
| Bug fix | A test that failed before the fix, named for the behaviour |

## 4. Running tests

```bash
REQUIRE_STORAGE=1 cargo test --locked      # all Rust tests; storage required
cargo test tenancy                          # only tests whose names contain "tenancy"
cargo nextest run                           # same tests with nextest, if installed
npm test                                    # front-end unit tests, in UTC
scripts/check.sh                            # every CI check, in CI's order; run before each push
```

The tests need PostgreSQL (with a user that may create databases) and, for uploads, the S3 server from `scripts/s3-setup.py`. See [README.md](README.md).

CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) runs the same checks on every push to `main`, on pull requests, weekly and on demand, against a new PostgreSQL 16 server and a local S3 server each time.

## 5. The current suite

389 Rust tests, 38 front-end unit tests and 2 doc examples (`cargo test --doc`, which coverage does not run):

| File | Tests | What they prove |
|---|---|---|
| `tests/isolation.rs` | 4 | **The route sweep.** Every route is listed with how it is swept and the ability it needs, and a route missing from the list fails the build. Signed in as a person who works for two look-alike companies, working in the first, every route is given each of the second company's ids: id routes answer 404, pages show nothing of the second company, and its data does not change. A second sweep signs in someone whose role has no abilities: every company route answers 403 with the ability check's message, even with that company's own ids, and nothing changes; a company route that names no ability fails. A third signs in an admin who has not verified their email address: every company route sends them to the verification notice (or 403 for JSON), and nothing changes (W1.3). The staff console's routes answer 404 to anyone who is not staff, with either company's ids (W1.1). The switch routes name the person's own companies, so they are swept with the other company's ids and need no ability; the switcher's list of the person's other companies is the one place the second company's name may appear, and only that exact entry is set aside before the pages are searched (W1.5) |
| `tests/abilities.rs` | 5 | **Roles and abilities (W1.8).** The ability matrix: each preset role (Admin, Staff, Viewer) has exactly its abilities, and a non-member has none; the same person has different abilities in different companies; ability names round-trip and unknown names fail; pages get `auth.can` for the current company, and guests get no abilities; pages name the company being worked in, not the person's first company, with its id and the person's other companies for the switcher |
| `tests/roles.rs` | 5 | Role changes: only admins change roles; moving a member and changing a role's abilities are each logged with old and new values; an unchanged role logs nothing; another company's members and roles are not found; a company always keeps at least one admin |
| `tests/tenancy.rs` | 15 | Each company sees only its own documents, by list and by ID; without a company every read and write fails with "no company is set", never an empty answer; the schema owner sees no company rows; no writes into another company; neither a version nor an upload can point at another company's document; Versions, Original files (W2.1) and the log are write-once, even for the owner (no update, delete or truncate); memberships are listed per user, also when an ordinary role owns the schema; the app role has no special powers; inside a company only that company's members are visible in `users`, while sign-in still finds anyone; a company sees only its own roles, cannot give a member another company's role, invent an ability, repeat a role name or remove a role in use; a log entry's payload can only be added, and only the purge role may blank it (never rewrite it), leaving the entry as it was (W2.4, D-147) |
| `tests/versions.rs` | 7 | **The core Document model (W2.1, D-149).** A Version takes its number from its Document (v1, v2, per Document) and a number is never used twice, even after the purge role removes the top Version; code cannot choose a number or count a Document back down; a Version without its Original file is refused as it is written, and an Original file without its Version at commit; a new Version passes the commit checks as the app's own database login after the guard has cleared the company (the bug fixed in migration 0021); a Derived file needs a Version of its own company, has one of a fixed list of kinds and one of each per Version, and is removed and made again but never changed, even by the owner; inside a company only its own Versions, Original files and Derived files exist |
| `tests/schema.rs` | 10 | Read from PostgreSQL's catalog, so new tables are covered too: every company table, and `users`, has forced row-level security and a policy; no check of ours waits for the commit, when the guard has cleared the company (W2.1); company tables are keyed by ULIDs; references between company tables include `company_id`, and every id column has a foreign key (one listed exception); every column, the framework's included, stores time with a time zone; each role's table rights, and the functions the app may run, are exactly as designed; no role has special powers; no security-definer function has a privileged owner; one database function per log is the only one that inserts into it: `activity_add()` for the Activity log and its payloads, `security_add()` for our Security log (W2.4, D-147) |
| `tests/auth.rs` | 15 | A wrong password is refused; a password alone does not sign in; password then code signs in; wrong and reused codes are refused; five wrong codes or passwords lock sign-in for a minute, whatever the email's letter case; the code step expires after five minutes and needs the password step first; each user is sent to the right code step; first sign-in enrols an authenticator, and enrolment refuses a wrong code; guests cannot reach the Inbox; sign-out ends the session; sessions end after 60 idle minutes |
| `tests/sessions.rs` | 5 | **Session length (W1.7, D-058, D-141).** A session that is never idle for an hour still ends 12 hours after sign-in, for company users and staff alike; a company's shorter idle time signs its people out, and only them: someone working in another company, and our staff, keep the standard 60 minutes; the sign-in page says why, and the old session cookie opens nothing; a session with no start time (signed in some other way) still ends, 12 hours after its first request |
| `tests/account.rs` | 11 | **The Account page (W1.7, D-141).** It lists only the person's own devices, this one first, described as people know them and without session ids; a device idle past the lifetime is not listed; signing out the other devices, or changing the password, ends every other session and deletes its row while this device stays; a wrong current password changes nothing, and wrong ones lock sign-in as wrong sign-in passwords do, at a password change too; a new password follows the reset's rules, the email rule using the person's own address; guests are sent to sign in; staff have the same page |
| `tests/recovery.rs` | 14 | **Recovery codes (W1.6, D-144).** Ten codes of ten characters without look-alikes; only a keyed hash of each is stored, and codes made under the previous app key still work; each works once and only for its owner; new codes replace the old ones, need a re-entry and are shown once; at the code step a recovery code signs in once and emails its owner, needs the password step, and wrong ones are slowed and count toward the lock; new codes work only once the person says they saved them, there are 15 minutes to do it, and the step needs a passed second step by the same person; the Account page says how many are left |
| `tests/passkeys.rs` | 13 | **Passkeys (W1.6, D-144).** A software device answers the server's options as a browser would: a passkey signs its owner in, but not on a site pretending to be ours, only for the challenge it answers, only when the device checked who the person is, and not when its signature counter goes back; a passkey is kept once, for one person; only its owner can use or remove it, and the last way in cannot be removed; names are trimmed and cut to 60 characters; devices know a person only by a random handle and are not asked for a second passkey; passkeys belong to `PASSKEY_DOMAIN` when it is set, and a domain that is not the site's is refused |
| `tests/passkey_sign_in.rs` | 10 | **The passkey as the second step (W1.6).** After the password, a passkey passes the step; the step needs the password step first; an answer is checked once; another person's passkey does not pass my step; refused passkeys are slowed and count toward the lock; the step offers only the ways the person has; a first passkey passes the step, but only as an answer to this sign-in's ceremony; someone with a second step cannot skip it by setting up another, and an app secret from before a first passkey does not work |
| `tests/authenticator.rs` | 3 | **Replacing the app (W1.6).** A code from the new app replaces the old one, which works until then and not after; starting and finishing need a re-entry; an unfinished replacement belongs to the device that started it until it is cancelled |
| `tests/account_passkeys.rs` | 7 | **Passkeys and the app on the Account page (W1.6, D-144).** A passkey added there signs in, is listed with when it was last used and left out of the next one's options, and another person sees none of it; adding and removing need a re-entry; only an answer to this device's options is added, once, under a name; a person removes only their own passkey (another's is a 404); the app goes when a passkey stays, and its codes stop working; the last way in stays, recovery codes not counting |
| `tests/factors.rs` | 7 | **Resetting two-step sign-in (W1.6, D-144).** An admin resets a member: the app, passkeys and recovery codes go, every session ends, it is logged, and the next sign-in asks for a new second step; only an admin resets; another company's people, and people of no company, are not found; someone who also works for another company is left to support; an admin does not reset themselves; `mfa:reset` resets anyone, staff included, and logs it in each of the person's companies; an unknown address changes nothing |
| `tests/reentry.rs` | 5 | **Password re-entry (W1.9, D-143).** Suspending a company is refused, and the page told to ask, until the password is typed again; a wrong one does not open it; a re-entry lasts 10 minutes and activity does not extend it; reactivating never needs one; signing in, "Sign out other devices" and a password change start the 10 minutes; wrong re-entries lock the address, and the one that locks it signs the session out and says why; an address locked from the sign-in page is told so and keeps its session; guests are sent to sign in |
| `tests/passwords.rs` | 6 | **Password reset (W1.3).** A reset link works once; it expires after 60 minutes; known and unknown addresses get the same answers, from the link request, the reset form and the password step; a new password must be 12 or more characters, not common, not the email name or the app's name, and not in a breach (the breach service is faked, and only the first five characters of the hash are sent); a breach-service outage does not block a reset but the other rules still apply; a reset signs out every session |
| `tests/verification.rs` | 3 | **Email verification (W1.3).** Signing in sends the link, and only the link opens company pages; a link works only for its own person and only for 60 minutes, and a changed link is refused; a verified person gets no more links |
| `tests/lockout.rs` | 6 | **Lockout (W1.3).** Ten failures lock an address for 15 minutes from every IP address, even for the right password; an unknown address locks and reads the same, whatever the letter case; wrong codes count, and a lock closes an open code step; a password reset lifts the lock; one IP address gets 100 failures an hour across addresses; one client is slowed after 5 a minute |
| `tests/password_rules.rs` | 3 | Breach answers are read by suffix; common passwords are found whatever their case; the email name and the app's name are refused |
| `tests/mfa.rs` | 6 | A corrupt secret is an error, never a pass; a code works once per time step and never for an older one; old codes and other people's codes are refused; spaces in a typed code are ignored; secrets are stored encrypted; the enrolment QR code is a PNG |
| `tests/uploads.rs` | 7 | An interrupted upload resumes and becomes a document, as Version 1 with its Original file (W2.1); a file storage refuses is never recorded: no Document, Version or Original file, and the upload stays in quarantine (object before row, D-075, D-149); a disguised program is rejected; file checks use content, not names; a colleague or another company gets "not found" on every upload route, and the owner can abort; a user without a company is refused; the web process cannot write checked files |
| `tests/inbox.rs` | 12 | The Inbox lists ready items oldest first and shows no other company's items or user secrets; filing moves on to the next item; a folder and a known type are required; nobody else can file my items; another company's document is a 404 identical to a missing one, whatever form the id takes; in one company, only the person who captured an item and Inbox reviewers see and file it (D-092); filing needs Contribute on the chosen Folder, and the picker offers only those Folders (W2.7, D-151); filed as Official, Version 1 is Official and the marking is logged, while filed as a Draft, or not yet filed, it stays a Draft (W2.2, D-036, D-150); filing takes a type from the company's own, never another company's or a retired one, asks only for that type's fields (a retired field's value is refused), and keeps each value by kind: exact decimals, an amount with its currency, a real date, a choice from the list, yes or no; blank values are left out (W2.3, D-153). Filing keeps the five standard details, all optional, the amount as an exact decimal in PHP unless another currency is chosen, and its log entry holds them with the title (W2.5) |
| `tests/document_types.rs` | 8 | **Document types in the database (W2.3, D-153).** Each company has its own 22 presets, and renaming one in company A leaves company B's alone; the app never sets or changes a preset key, nor a field's kind, type or id; names and aliases never repeat within a company, whatever the capitals; at most 200 types and 40 fields; a preset, or a type or field in use, is never deleted; a Document's details hold only its type's fields, each value fitting its kind (an amount's currency in capitals and nothing else in it; real dates and numbers), and a Document without a type holds none; yes and no are kept as true and false. Refusals are checked as the app, by reason |
| `tests/document_type_changes.rs` | 10 | **The Document types page (W2.3, D-153).** Only admins see and change types (403 for Staff on every route, with nothing changed or logged); a change in company A leaves company B alone; names, aliases and choices are checked with a message and tidied; the limits are form errors; types and fields are added, changed, reordered, retired and restored, each logged with old and new values, and saving without a change logs nothing; a used type or field, or a preset, is retired, never deleted; only admins read the entries |
| `tests/details.rs` | 10 | **Details after filing (W2.5, D-156).** As the app's role, the database refuses, by reason, an amount with a third decimal, sixteen digits, NaN or infinity, an amount without a currency or the reverse, an unknown currency, dates outside 1900 to 2100, and a title or reference that is blank, untrimmed or too long; it counts every change to a detail itself and nothing else, and an old date never stops a move. Through the route, Contribute changes the title, details and type, also with an Official Version; View is a 403 and logged, and no access, an Inbox item or company B's Document a 404, for an admin of both companies too; the entry holds the old and new values of only what changed, with the labels, and saving the same values another way logs nothing; a save from an older page is refused; changing the type drops the old values from the Document and keeps them in the entry; a retired field or option is kept or cleared, never set anew; View reads the details, Contribute also the history |
| `tests/document_lists.rs` | 5 | **A Folder's list (W2.5, D-156).** Filtered by a range of each date with both ends included, by amounts in one currency, by type, by text the reference contains (% and _ are only characters) and by the exact value of the chosen type's field, numbers as numbers; sorted by every standard detail both ways, blanks last, amounts by currency with PHP first; only the Documents directly in the Folder, a 404 without View, for company B's Folder and for a Confidential one the admin has no grant on; 50 a page with the total, and the last page when asked for one past the end |
| `tests/version_states.rs` | 5 | **Version states in the database (W2.2, D-150).** A Version starts as a Draft and records the number of the Official it was added against, which nobody may give and which never changes; marking one Official supersedes the current one in the same statement, and with the moves switched off the unique index alone still refuses a second Official; only the Official is withdrawn, only with a reason that is not blank, and a restored Version keeps no reason; every other move (back to Draft, Superseded by hand, the same state again, an Inbox item made Official) is refused by reason as the app's role, which cannot change which Version a state is for or remove one; each company sees and moves only its own states |
| `tests/version_marking.rs` | 4 | **Marking Official and withdrawing (W2.2, D-150, D-037).** A Manage holder marks a Version Official (the old one Superseded), withdraws it with a reason, and restores Superseded and Withdrawn Versions, each change logged with the Version's number, old and new state, the note and the reason; Contribute gets a 403 (logged in our Security log), someone who cannot open the Folder a 404, and another company's Version or an Inbox item's a 404, with nothing changed; marking the Official again, withdrawing a Draft or giving no reason are form errors; the entries are read by Folder level |
| `tests/folders.rs` | 10 | **Folders and grants in the database (W2.7, D-151).** A Folder never goes inside itself, however deep the move; Folders side by side never share a name (whatever its case); a Folder sits only in a Folder of its own company, and a grant names one role or one member of its own company; grants sit only on top-level and restricted Folders, and each Folder follows the right list; a filed Document is always in a Folder of its company; a person holds their highest level from their role and their own grant, and an admin holds Manage everywhere; each company sees only its own Folders and grants as the app role, and `folder_access()` needs a company |
| `tests/folder_pages.rs` | 4 | **The Folders page (W2.7, D-151).** Each person sees only the Folders they can open, with another company's Folders absent from the props; a Folder inside follows the one above unless it is restricted; creating needs Admin at the top and Manage inside; renaming and deleting need Manage, and a Folder that holds anything is not deleted |
| `tests/folder_changes.rs` | 8 | **Changing who can open what (W2.7, D-151).** Every access change asks for a password re-entry first; a Manager gives, changes and removes access, each logged in the Activity log; access changes take Manage on the Folder (403, or 404 without View), logged in our Security log; a grant names someone of the company, on a Folder with its own list; restricting copies the list and lifting it drops it (Manage on the parent); moving a Folder changes whose list it follows, and takes Manage where it is and where it goes; moving a Document changes who can open it on the next request |
| `tests/folder_model.rs` | 2 | **Folder access against a model of the rules (W2.7, D-151, W2.8, D-152).** A matrix of every level against every need, for a Folder and a filed Document (an Inbox item and another company's Folder are 404); then 24 seeded runs of 30 random steps (give or change a grant, remove one, move a Folder, restrict one or lift it, mark one Confidential or unmark it) each compare the Folders, grants, which Folders are Confidential, `folder_access()` and both access panels (each person's ways in, and everyone who can open each Folder; W2.9) with a small model of the rules after every step; a change the admin making them cannot manage, because a Folder involved is Confidential, must be refused; and they count that each kind of step ran |
| `tests/confidential_folders.rs` | 3 | **Confidential folders in the database (W2.8, D-152).** Marking is refused, as the app, by reason, until a person or a role without `admin` manages the Folder (Manage for the Admin role or View for a person does not count), and on a Folder that follows another; a marked Folder keeps its own list; everything inside a marked Folder is Confidential, Restricted subfolders included, whatever a writer sets, and a Folder moved in or out follows at once; there an admin holds only what a grant gives, a grant to the Admin role included |
| `tests/confidential_pages.rs` | 5 | **Confidential folders through the app (W2.8, D-152, D-055, D-056).** Marking needs a re-entry, Manage (403 for View, 404 without it) and someone besides the admins managing it, and is logged; then the admin gets a 404 there, a marked Folder keeps its list (no lifting Restricted, no move that would lose it), and unmarking is logged. An admin who adds themselves needs a re-entry, the `admin` ability and a Confidential folder (404 for others), gets a grant of their own (raised, never lowered: the same level again is a form error), is logged with the old and new level, and the Folder's managers, or else the other admins, get one email each. An admin without a grant gets nothing from inside: not in the page's Folders or its HTML, the filing picker, a move into it, its Document or Versions (404), or the Activity log (its Document, Versions and subfolders, also one deleted while Confidential), and sees only the closed Folder's name and list; a Folder holding one is "not empty" without naming it; a closed Folder inside shows only once the one above opens for them |
| `tests/no_hints.rs` | 5 | **Why, who, and no hints (W2.9, D-154, D-056).** In two look-alike companies, a Folder with 10 Documents, 3 of them in a Restricted subfolder, shows 7 to someone who manages it but cannot open the subfolder, with no trace of the other 3 on the Folders page (props and HTML), in the filing picker, in the Activity log or on the Version and Document routes; "Why can I open this?" gives every way in, highest first, and never names a Folder the person cannot open; "Everyone who can open it" goes to Manage holders only, and never for a Confidential folder an admin cannot open; a Document's answers are its Folder's; someone who can open nothing gets the same page in a full company as in an empty one, and a Folder whose only contents are hidden reads like an empty one |
| `tests/trash_rules.rs` | 5 | **Trash and permanent delete in the database (W2.10, D-155, D-041).** As the app, by reason: what is in Trash changes in nothing but its mark, and nothing is added to it; an Inbox item, the Official Version and a Document's last Version outside Trash never go there; the purge functions refuse anything not in this company's Trash, another company's item and a Version of a Document in Trash, and remove one item whole and nothing of any other; the app deletes no Document, Version or file record and blanks no payload itself; a purged Version takes the upload it came from, unless another Version holds the same file |
| `tests/trash.rs` | 7 | **Trash through the app (W2.10, D-155, D-056).** In a look-alike pair: a Document goes and comes back as it was, with no re-entry; a Version comes back in its state, and the Official and the last one stay, each told why; Contribute covers only a Draft they added (403 otherwise, logged); a trashed item is a 404 everywhere else, is not counted, and keeps its Folder from being deleted; another company's Trash and a Confidential folder's are a 404; the page lists what each person may restore and is byte for byte the same when what is there is hidden as when nothing is; its entries stay readable by Folder level |
| `tests/permanent_delete.rs` | 8 | **Permanent delete (W2.10, D-155, D-041, D-082).** A Document goes with everything of it and leaves one entry, and its files go by a job; a single Version goes and its number is not given again; each of admin, Manage, a re-entry, a category and a reason is needed; the entry is read by admins who manage the Folder, and once the Folder is gone by admins unless it was Confidential; an erasure blanks every earlier entry about the Document, or only the Version's own, and keeps no title; the job removes files no Version names, keeps a shared one and refuses another company's (needs the S3 server); a failed removal never brings rows back |
| `tests/jobs.rs` | 1 | A scan job given the wrong company touches nothing: the upload stays quarantined and no document or log row is written |
| `tests/database_login.rs` | 4 | `db:check-login` accepts `recordant_app` as provisioned, and reports every way a login could escape row-level security (superuser, bypass, role or database creation, membership of another role, owning tables, functions, a schema or the database); the command fails for the test login |
| `tests/time.rs` | 2 | On a database server set to Asia/Manila, times read back as written, and database sessions still last exactly 60 idle minutes |
| `tests/companies.rs` | 6 | **Companies (W1.1).** The console's database role reads no document content (nor a Version's number, an Original file's key, hash, media type or name, or a Derived file); it lists companies with their member count and stored size (Original files only, D-149), and creates a company with its three preset roles; a company holds only valid names, TINs, statuses and idle times (15 to 60 minutes, W1.7); a staff account never belongs to a company, nor a member becomes staff; a suspended company is hidden from sign-in and keeps its data |
| `tests/suspension.rs` | 2 | A suspended company's people cannot sign in, and are told why; a suspension ends access on the next request of anyone signed in |
| `tests/staff.rs` | 4 | `staff:create` makes a staff account with no company and no known password, or marks an existing person without a company; a company member never becomes staff; it needs an address and a name |
| `tests/console.rs` | 6 | **The staff console (W1.1).** Staff land on the console; they create a company with its preset roles, and a new company needs valid details; they suspend and reactivate a company; no console route shows document titles, file names, hashes or people's details, the invited first admin's name and address included; staff invite a company's first admin (W1.4, D-145): it needs a re-entry, only for a company with no members and no invitation waiting, the row says until when the link works and when it has expired, re-sending needs a re-entry and restarts the days, cancelling does not, and a second cancel is a 404 |
| `tests/invitation_records.rs` | 7 | **Invitations in the database (W1.4, D-145).** Each company sees only its own invitations, and an invitation's role is one of its company's roles; one open invitation per address per company, and addresses are stored trimmed and lower-cased; a link's company is found by its token's hash only while the company is active, and without a company every read fails; the console's functions invite a first admin only into an active company with no members and no invitation waiting, log it, and re-send, cancel and list only the invitations staff sent, even when the console's role updates the table directly |
| `tests/invitations.rs` | 13 | **Invitations (W1.4, D-145).** An admin's invitation sends one email whose link works, and only a hash of the token is stored; only admins invite; members, addresses already invited and another company's roles are refused; at most 50 waiting per company (cancelled and expired ones do not count) and 20 sends an hour per person, across companies; a link works for 7 days and once; re-sending ends the old link and restarts the days; cancelling ends it; another company's invitations are not found; a new person joins only the inviting company, verified, with the role and password chosen; someone with an account signs in to join and is verified; staff and members cannot join; our staff's first-admin invitation says "Recordant" and makes an Admin; every step is logged with who and what |
| `tests/invitation_links.rs` | 5 | **The invitation link page (W1.4, D-145).** It names the company, the inviter and the role, never the token's hash; a new person is refused a weak or mismatched password or a blank name, then accepts and goes through two-step setup and recovery codes to the Inbox without the password again; the link then works no more; someone with an account is offered "Sign in to join", the new-person form does not touch their account, and signing in (both steps) brings them back to join; another signed-in account is told whose link it is and cannot join or make an account; a staff address cannot use a link; an expired or unknown link says so and shows nothing of the invitation; someone working in another company who joins is led to the new company's switch step, and stays where they were until they confirm it is them (W1.5); a link that slipped through to someone already a member says so and changes nothing |
| `tests/switching.rs` | 17 | **Several companies and the switch (W1.5, D-146).** Sign-in lands in the company worked in last; the switcher names only the person's other active companies; a switch asks for a fresh code (never a recovery code) or a passkey, moves every page to the new company and ends any password re-entry; a code already used does not switch again, nor does a passkey answer used once or another person's passkey; wrong answers are slowed, count toward the lockout and the tenth signs out, for codes and passkeys alike; an address locked elsewhere cannot switch; someone with only a passkey is sent to it, and someone without one gets no passkey options; the company the person is in, one they left or never joined, a suspended one and one that does not exist all answer 404 and spend nothing; a tab still on the old company is refused (reload for Inertia, 409 for fetch) and a typed URL opens in the current company; someone working in a suspended company is moved to their next one and told why; a switch from the browser reloads the whole app |
| `tests/activity.rs` | 4 | **Access entries and "no log, no access" (W2.4, D-147).** Ten views of one Version by one person in 10 minutes make one entry, with the IP address and "Chrome on Windows"; another Version, another person or the next 10-minute bucket on the clock (time travel) makes another; every download is its own entry, and none has a payload. With the log made unwritable (its grant revoked in the test's transaction) a view and a download each get no receipt, but a 503 with the person's message. The database keeps one view per bucket (a second writer is refused by the unique index), keeps buckets on 10-minute boundaries, and allows an IP address and device only on access entries, which must have them. Reading the log (D-147, D-056, D-151): an admin sees every entry, with the IP address and device of access entries; for a filed Document, Manage shows every entry and Contribute only its changes, and View nothing; Folder entries need Manage on the Folder, and company-wide entries are for admins; a Folder the reader cannot open hides its entries even from Staff; an admin who does not review the Inbox and Staff see no entry about someone else's Inbox item or upload; no one sees another company's entries; payloads are readable. The `Logged` receipt cannot be made outside `src/activity.rs` (`compile_fail` doc example) |
| `tests/switch_log.rs` | 3 | **Switches in our Security log (W1.10, W1.5, D-148, D-146).** A refused switch step and a switch are each a row with the person, the company switched to and the one left, and the reason for a refusal; a move off a company suspended while the person worked in it is a row naming both; a switch without its row answers an error |
| `tests/console_log.rs` | 3 | **Our staff console in our Security log (W1.10, W1.1, D-148).** Creating, suspending and reactivating a company, and inviting, re-sending and cancelling its first admin, are each a row with the staff member and the company; `staff:create` is a row naming the new staff account; a console action without its row answers an error |
| `tests/people.rs` | 5 | **The People page (W1.4, D-145).** Only admins reach it; it lists members with their roles, the company's roles and the invitations waiting, with whether each has expired; a bad invitation is refused with its reason; sending and re-sending need a re-entry, cancelling does not; the admin sees the same answer whether or not the address has an account |
| `tests/home.rs` | 1 | The welcome page renders |
| `tests/security_log.rs` | 3 | **Our Security log (W1.10, W2.4, D-147, D-148).** Every event is stored with its fixed name, the person, the person it was about, the companies and its reason from a fixed list; outside a request a row has no origin, and during one it records the IP address and device the middleware kept in the request's context; the app adds rows with no company set and inside a company's transaction, but reading, changing, deleting and truncating are refused by reason, as are typed text in an event name or a reason; the owner cannot change, delete or truncate them either |
| `tests/log_markers.rs` | 2 | **Nothing typed reaches a log row (W2.4, D-147, W1.10, D-148).** Every event that carries text is written with markers (a title, a filename, a detail value, a reason, a name, an email address, and a user agent) through the typed writer, a real invitation, a view, a download and a Security log event; no column of any Activity log entry or Security log row holds a marker, while the payloads do, proving they were planted. Fails if the writer copies a payload into the entry or stores the raw user agent. A failed sign-in with an address nobody has, and a wrong password for a real person, are rows (with no person, and with the person) that hold neither the typed address nor the typed password; fails if either is stored or the rows are not written |
| `tests/sign_in_log.rs` | 6 | **Sign-in in our Security log (W1.10, D-148).** A wrong password for a known and an unknown address, the right one, a wrong and a right app code, recovery code and passkey, sign-in itself and sign-out are each a row with the person (none for an unknown address, whose typed text is nowhere in the log), the reason, the IP address and the device; ten wrong passwords lock the address with a row, and a password while locked is refused with one; a suspended company's person is refused with the reason, while another company's person signs in; and when the sign-in's row cannot be written the person is not signed in |
| `tests/session_log.rs` | 6 | **How sessions end, in our Security log (W1.10, D-148).** Twelve hours and a company's idle time each end a session with a row and its reason (the other company's person, idle as long, stays in), as do "sign out other devices" and a re-entry lock with its sign-out; a sign-out whose row cannot be written still signs out, and signing out other devices without its row answers an error, though they are signed out. The standard 60 idle minutes end a session by forgetting it, so the app sees no request to log |
| `tests/two_step_log.rs` | 4 | **Two-step changes in our Security log (W1.10, D-148).** On the Account page new recovery codes, an app replaced, removed and set up again, and passkeys added and removed each write a row naming the person; so do an app or a first passkey set up at a first sign-in, a reset by a company admin (naming the admin, the member and the company) and one by `mfa:reset` (naming no one who did it). New recovery codes without their row answer an error |
| `tests/password_log.rs` | 3 | **Passwords in our Security log (W1.10, D-148).** A change on the Account page, a reset link asked for (with no person for an address without an account, whose typed text is nowhere in the log) and a reset done each write a row; a change without its row answers an error |
| `tests/access_log.rs` | 4 | **Refused access in our Security log (W1.10, D-148).** A 403 from the ability check is a row with the person, the company and the missing ability, in company A and in company B, also when the check runs inside the company's transaction (logged after its rollback, which would otherwise take the row along); an admin is let in with no row; the console's 404 to someone who is not staff and a page drawn for another company (the row names the company being worked in) are rows too, while staff and a page of the current company write none; a refusal stands when its row cannot be written |
| `src/reentry.rs` (doc example) | 1 | **`compile_fail`:** a password re-entry proof cannot be made by hand outside `src/reentry.rs`, so role changes cannot be called without a re-entry (W1.9) |
| `src/activity.rs` (doc example) | 1 | **`compile_fail`:** a `Logged` receipt cannot be made by hand outside `src/activity.rs`, so nothing can be served without its committed log entry (W2.4, D-060, D-147) |
| `resources/js/lib/format.test.ts` | 7 | Times show in Manila time whatever the machine's zone; the year turns at Manila midnight; the same instant reads the same in any offset; microseconds from the server are accepted; a time without an offset is refused; a date is the Manila calendar date; a TIN is grouped as on the BIR certificate (`npm test`) |
| `resources/js/lib/company.test.ts` | 3 | Every request carries the company its page was drawn for: the first page's company, then each new page's, and none for a page outside a company (W1.5) |
| `resources/js/lib/recovery-codes.test.ts` | 1 | What Copy and Download give: the codes one a line, after a heading saying each signs in once, ending with a newline |
| `resources/js/lib/document-types.test.ts` | 9 | **The type picker and the Document types page (W2.3, D-153).** A name typed in any capitals finds its type, and so does an alias, a name winning over an alias; part of a name finds nothing; the list shows each type's aliases; aliases are typed on one line separated by commas and options one per line, without blanks; a field moves one place up or down, never past either end; each kind is named in words |
| `resources/js/lib/folders.test.ts` | 7 | Each Folder is followed by those inside it, by name whatever the case; a Folder whose parent the person cannot see is drawn at the top; `within` finds a Folder and everything inside it; a Folder moves only into one the person manages, never into itself; a Folder with its own list can be marked Confidential, and one inside a marked Folder is Confidential already (W2.8); each way in is told in words, to the person themselves and to whoever manages the Folder (W2.9) |
| `resources/js/lib/trash.test.ts` | 2 | A Document in Trash goes by its title and a Version by its number and Document, each with its own address; only a clean-up or mistake is said to be recoverable, for up to 120 days (W2.10, D-082) |
| `resources/js/lib/webauthn.test.ts` | 9 | Passkey JSON both ways, as the server reads it: base64url without padding, every byte round-trips, creation and request options become what the browser API takes, the browser's answers become the JSON a software passkey sends, the prompt's failures are said plainly, a first passkey name from the device, and a refused request keeps its first message per field so a re-entry can be asked for |

Other checks in `scripts/check.sh` and CI:

| Script | What it checks |
|---|---|
| `scripts/check-ignored-tests.sh` | No test is switched off without a written reason (`#[ignore = "..."]`); reasoned ones are listed |
| `scripts/check-managed-postgres.sh` | Provisions roles with `database/provision.sql`, migrates as the ordinary owner it creates, then logs in as `recordant_app` as production does: `db:check-login` passes for the app and fails for the owner; without a company every query fails; the app cannot switch role, switch off row-level security or write outside its grants; isolation and the sign-in lookup hold; companies are created through the console's functions, which our console role owns, and that role reads no document titles; `users` shows only the company's members to the app's login; and, on real concurrent connections, two Folder moves cannot make a loop, two markings leave one Official Version, two Document types named alike at once are refused, and two moves to Trash never leave a Document without a Version (W2.7, W2.2, W2.3, W2.10); permanent delete, through functions our purge role owns, works as the app's login and only from Trash |
| `scripts/check-coverage.py` | Line coverage stays above its floors: overall, and for each security-critical module (§7) |
| Semgrep, `.semgrep/recordant.yml` | Registry rules for Rust, TypeScript, React, Actions, secrets and SQL injection, plus ours: time from the app clock, the company set only by `tenancy.rs`, the staff flag set only by `staff:create`, company tables queried only through `tenancy::within`, `users` queried outside it only by sign-in code, transactions opened only by the guard, Versions and Original files recorded only by `versions::add`, a Version's state changed only in `src/versions.rs` (W2.2), `documents` read only through the Folder check and the few places D-151 names (W2.7), the purge functions called only by `src/trash.rs` (W2.10), Security log rows written only by its writer and never inside a transaction, and no security event left in the app log, pages format times only through `lib/format.ts`, no debug output, no HTML injection |
| `scripts/check-agent-skills.py` | The agent skills in `.agents/skills/` are well formed, each is linked from `.claude/skills/` and listed in `AGENTS.md`, and every file, script and framework guide they name exists |
| CodeQL (`.github/workflows/codeql.yml`) | Code scanning of Rust, TypeScript and workflows; any finding fails the run, except two reviewed false positives limited by file (D-138): made-up passwords in tests, and the one SHA-1 the breach check needs |
| `scripts/check-the-checks.sh` | Every check above fails on a planted break, for that reason: 30 breaks (runs weekly and when a check changes) |

`tests/browser/inbox-flow.cjs` is the browser check of the whole Inbox flow, and `tests/browser/console-flow.cjs` of the staff console: the empty state, form errors, creating, sorting, suspending behind its confirmation, reactivating, the keyboard path, and no sideways scrolling on a phone; `tests/browser/account-flow.cjs` of the Account page: two devices, the keyboard path, refused and accepted sign-outs and password changes, and the page on a phone; `tests/browser/two-step-flow.cjs` of recovery codes and replacing the app; `tests/browser/passkey-flow.cjs`, with Chrome's virtual authenticator, of passkeys: the first sign-in, the passkey step and its failure, and the Account page's passkeys and app, behind a re-entry; `tests/browser/invitation-flow.cjs` of invitations; `tests/browser/switch-flow.cjs` of the company switcher: the keyboard path, the switch step, a wrong and a right code, an old tab reloading into the new company, the phone menu and Stay; and `tests/browser/folder-flow.cjs` of the Folders page: creating, renaming and moving Folders, restricting one behind a re-entry, giving and removing access, a refused delete, a Staff member's narrower view and the page on a phone; `tests/browser/access-flow.cjs` of who can open a Folder and why: the "Why can I open this?" panel by keyboard, everyone who can open it for a Manage holder, a Viewer without that list or any hint of a Restricted Folder, and a phone; `tests/browser/trash-flow.cjs` of Trash: restoring a Version, a permanent delete from the keyboard with the password asked for in between, a colleague without it, a Viewer with nothing to restore, and the page and dialog on a phone; and `tests/browser/document-types-flow.cjs` of the Document types page: adding a type with aliases (a taken name refused), a text and a choice field, moving a field and changing its choices, retiring a field, retiring and restoring the type, deleting it once nothing uses it, no Delete on a preset, Staff's missing link and 403, and the page on a phone (see README). They are run by hand for now; they join CI with the Playwright suite (Q7).

## 6. Checking that a test can fail

A test that cannot fail is worse than none, because it gives false comfort. When a test guards a security or data rule, break the rule on purpose once and watch the test fail, then restore the code. For example, the Inbox test above was checked by listing uploads outside `tenancy::within` and without the user filter: it failed at `waiting` (5 instead of 2). The schema tests were checked with a throw-away migration that switched off forced row-level security, dropped a foreign key, added a column without a time zone and granted an extra right: exactly those four tests failed. Mutation testing (`cargo mutants`, Q3) will do this automatically for critical code.

## 7. Critical modules and coverage

Coverage floors are the coverage measured when each was set, rounded down. They only go up (`scripts/check-coverage.py`). The target for critical code is 95% of lines (Q3).

| Module | Why it is critical | Floor |
|---|---|---|
| `src/tenancy.rs` | The company guard | 97% |
| `src/abilities.rs` | Decides what a person's role lets them do | 95% |
| `src/roles.rs` | Role changes: admins only, logged, never the last admin | 96% |
| `src/passwords.rs` | What a new password must be | 98% |
| `src/lockout.rs` | Sign-in slow-down and lockout | 100% |
| `src/http/handlers/passwords.rs` | Password reset | 100% |
| `src/http/handlers/verification.rs` | Email verification | 94% (the rest passes on errors other than a bad link) |
| `src/http/handlers/auth.rs` | Sign-in, MFA, lockout, sign-out | 96% |
| `src/http/handlers/inbox.rs` | Shows and files company documents | 96% |
| `src/http/handlers/uploads.rs` | Accepts files from the browser | 95% |
| `src/jobs/scan_upload.rs` | Decides whether a file is safe | 95% |
| `src/mfa.rs` | Authenticator codes and secrets | 93% (the rest maps library errors that cannot be triggered) |
| `src/console/database_login.rs` | Refuses a database login that could escape isolation | 92% (the rest is the success message, reached only by a real `recordant_app` login in `scripts/check-managed-postgres.sh`) |
| `src/console/staff.rs` | Makes staff accounts, never from a company member | 97% |
| `src/http/handlers/console.rs` | The staff console: companies, suspension, first admins | 98% |
| `src/http/middleware/staff.rs` | Hides the console from anyone who is not staff | 100% |
| `src/sessions.rs` | When a session passes its 12 hours or its company's idle time | 100% |
| `src/http/handlers/account.rs` | Signed-in devices and password changes | 98% (the rest is the security log's fields, read only when a log subscriber listens) |
| `src/http/middleware/session_limit.rs` | Signs out a session 12 hours after sign-in, or after its company's idle time | 100% |
| `src/reentry.rs` | Password re-entry: the 10 minutes, the proof, and wrong passwords toward the lockout | 95% (the rest is the security log's fields, read only when a log subscriber listens) |
| `src/http/handlers/reentry.rs` | Checks the password typed into the re-entry dialog | 100% |
| `src/passkeys.rs` | Makes and checks passkeys; the last way in cannot be removed | 94% (the rest maps webauthn-rs errors that cannot be triggered) |
| `src/recovery.rs` | Recovery codes: keyed hashes, each works once | 95% (the rest maps app-key errors that cannot be triggered) |
| `src/factors.rs` | An admin's reset of a member's two-step sign-in | 100% |
| `src/console/two_step.rs` | `mfa:reset`, the operator's reset | 100% |
| `src/http/handlers/passkeys.rs` | Adds and removes passkeys on the Account page | 100% |
| `src/http/handlers/authenticator.rs` | Sets up, replaces and removes the app on the Account page | 98% |
| `src/invitations.rs` | Who may invite, how long a link works, and that it joins only its own company | 98% (the rest is reached only when two people use one link at once) |
| `src/http/handlers/people.rs` | The People page: admins invite, re-send and cancel | 100% |
| `src/http/handlers/invitations.rs` | What an invitation link offers, and to whom | 97% |
| `src/http/handlers/switching.rs` | The switch step: a fresh second step before working in another company | 91% (the rest is the security log's fields and a 404 reached only when a membership ends during the step) |
| `src/http/middleware/company_tabs.rs` | Refuses requests from a tab still on another company | 100% |
| `src/activity.rs` | The Activity log's writer, the receipt that serving a file needs, view grouping, and who reads what | 99% |
| `src/security.rs` | Our Security log's writer | 100% |
| `src/document_types.rs` | Document types and their fields, the values filing keeps, and every change admins make | 98% |
| `src/details.rs` | A Document's details: what may be entered, who changes them, and each change logged | 99% (the rest is the 404 for a Document that vanishes during the check) |
| `src/document_list.rs` | A Folder's list: its filters, order and pages | 100% |
| `src/trash.rs` | Trash and permanent delete: who moves what there and back, and what a delete needs | 98% (the rest is the 404 for an item that vanishes during the check) |
| `src/http/handlers/trash.rs` | The Trash page and its routes | 100% |
| `src/jobs/remove_files.rs` | Removes a deleted Version's files, and only those no Version names | 96% |
| `src/versions.rs` | Records each Version after its file is stored, and moves its state: one Official per Document, Manage only, each change logged | 98% |
| `src/storage.rs` | Stores Original files and gives the receipt a Version needs | 98% |
| `src/access.rs` | The Folder check: who may open, change or manage what | 98% |
| `src/folders.rs` | Every change to Folders and to who can open them | 98% |
| `src/http/handlers/folders.rs` | The Folders page: what each person sees and may change | 97% |
| `src/http/handlers/documents.rs` | Moving a filed Document between Folders | 100% |
| `src/http/handlers/versions.rs` | Marking a Version Official and withdrawing it | 100% |
| All code | | 94% |

Review this list at each stage. Every new module that guards access, data or files joins it.
