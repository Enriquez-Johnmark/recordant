# Recordant application

Recordant is a document management system for Philippine companies. Many client companies share one database, and **company A must never see company B's data**. This repository is the application, in the Laravel for Rust layout: Laravel for Rust (`laravel-rust =0.3.0`), Inertia v3 with React 19, TypeScript and Tailwind 4 (shadcn/ui), and PostgreSQL 16 with forced row-level security. The plan and every decision live in `docs/planning/` (`ROADMAP.md`, `DECISION-LOG.md`).

Commands below run from the repository root.

## Layout

- `src/app.rs`: application setup (migrations, auth, routing, middleware).
- `src/routes/web.rs`: routes.
- `src/http/handlers/`: handlers by resource; `console.rs` is our staff console, `account.rs` the Account page, `people.rs` the People page, `activity.rs` the Activity page and its export (W5.4), `invitations.rs` the page an invitation link opens, `switching.rs` the switch to another company (W1.5), `folders.rs` the Folders page, `uploads.rs` sending a file to the Inbox or, with `start_version`, as a new Version of a Document (W2.13), `documents.rs` the Document page (W2.13), moving a filed Document (W2.7) and changing its details (W2.5), `saved_filters.rs` saving, sharing and deleting a filter of that list (W2.12), `versions.rs` marking a Version Official or withdrawing it (W2.2) and its labels (W2.6), `trash.rs` the Trash page and its routes (W2.10), `contacts.rs` the Contacts pages and their import (W6.1), `projects.rs` the Projects pages (W6.2) and `document_types.rs` the Document types page (W2.3) and the suggested Folders on it (W2.6). `src/http/middleware/`: middleware, including shared Inertia props, `require_staff` (404 to anyone who is not staff) and `company_tabs` (refuses a request from a tab still on another company).
- `src/tenancy.rs`: **the company guard**. Every company query runs in `tenancy::within`.
- `src/abilities.rs`: **the ability check**. Handlers get their company from `abilities::require(session, user, Ability::...)`, which answers 403 when the person's role lacks the ability and logs the refusal; a check inside a company's transaction is `abilities::within_requiring`, which logs after the rollback. `src/roles.rs`: role changes (admins only, logged).
- `src/models/`: models (only for tables without `company_id`).
- `src/jobs/`: queued jobs. The scan job runs on the separate worker. It makes a checked file a new Document, or a Version of the Document the upload names in `for_document_id`, after `access::cannot_add_version` has looked again at the right to add one (W2.13, D-158); such an upload is told to its uploader alone, never to an Inbox reviewer.
- `src/passwords.rs`: the rules for a new password (`GoodPassword`). `src/lockout.rs`: sign-in slow-down and lockout. `src/sessions.rs`: the 12-hour limit and a company's shorter idle time (W1.7). `src/reentry.rs`: password re-entry before dangerous actions (W1.9): take the proof from `reentry::require(&session)?` and pass it on; never mint one.
- `src/activity.rs`: **the Activity log's one writer** (W2.4): add entries with `activity::record` and a typed `Event`; log a view or download with `activity::record_access`, and serve nothing without its `Logged` receipt; read with `activity::read`, and a Document's own entries for its page with `activity::of_document` (W2.13). `src/activity_words.rs`: **what each entry says** (W5.4, D-162), for a Document's page, the Activity page and its CSV alike: a new `Event` needs its kind in `ACTIONS` and its sentence there, or `tests/activity_words.rs` fails; name a Folder or a person only through `Names`, which holds what the reader may know. `src/activity_list.rs`: the Activity page, its filters (`Asked`) and its CSV; nothing there counts entries for the reader, and a file is given only after `activity::export` has committed its own entry. `src/security.rs`: our Security log's writer (W1.10): `security::record` for an event whose action fails without its row, `security::record_or_report` for a refusal or sign-out that stands either way; never inside a transaction, whose rollback would take the row along. Never insert into either log any other way.
- `src/chain.rs`: **the check of the Activity log's hash chain** (W5.1, D-161), run by `activity:verify [company]` (`src/console/activity_chain.rs`). The database makes the links (`database/sql/0035_hash_chain.sql`): `tenancy::within` calls `chain_new_entries()` as the last thing in a company's transaction, and an entry without its link cannot be committed. A new column on `activity_log`, `activity_payloads` or `activity_chain` goes into the fingerprint in both places, under a new format name, or `tests/hash_chain.rs` fails. No screen or text calls the log tamper-evident before W5.6 (D-029).
- `src/versions.rs`: **the one place a Version is recorded** (W2.1): `versions::add` takes the `Stored` receipt that `Storage::put_original` (`src/storage.rs`) gives once the file is stored (object before row), and the Document gives the number. Versions and Original files never change; Derived files may be removed and made again. A Version's state (W2.2) lives beside it in `version_states` and changes only through `versions::mark_official`, `versions::withdraw` and `versions::file_as_official`; the database refuses every other move and keeps one Official per Document. Its revision label and issue status sit there too and say nothing about the state (W2.6, D-157); they change only through `versions::label`, and filing sets Version 1's with `versions::file_with_labels`.
- `src/signatures.rs`: whether a PDF holds a digital signature (W2.11, D-159). The scan job asks and the `Stored` receipt carries the answer to `original_files.digitally_signed`: true, false, or empty for a PDF nobody checked, which counts as signed (and for other files). A signed PDF is never rewritten: the database refuses a PDF as a Derived file of one, so its text goes in a sidecar. Screens say "Contains a digital signature" (`resources/js/lib/signatures.ts`), never "valid".
- `src/access.rs`: **the Folder check** (W2.7, D-151): a person's level (View, Contribute, Manage) on a Folder comes from the database's `folder_access()`; join it in any query that lists or counts Documents. `folder_access_paths()` gives every way a person gets in, and `folder_access()` is the highest of them, so `access::why` and `access::everyone` (W2.9, D-154) can never disagree with the check; change who gets in there and nowhere else. Check inside `access::within` with its `Gate` (`gate.folder`, `gate.document`): 404 without View, 403 with less, the refusal logged after the rollback. Admins manage every Folder except a Confidential one (W2.8, D-152), where they hold only what a grant gives; `folders::closed` lists the ones an admin may see by name and add themselves to (`folders::add_admin`). `src/folders.rs`: every change to Folders and grants, each with its Activity log entries; changes to who can open what take the `Reentered` proof. Semgrep keeps reads of `documents` to these, the Activity log's reader, the Inbox and the jobs.
- `src/trash.rs`: **Trash and permanent delete** (W2.10, D-155). Trash is a mark (`trashed_at`, `trashed_by`) on a Document, or on a Version's row in `version_states`; everywhere but here a trashed item is a 404 (`gate.document` leaves it out), so a query that lists or counts Documents or Versions adds `trashed_at IS NULL`. Versions go there and back through `versions::trash` and `versions::restore`. Permanent delete takes the `Reentered` proof, an admin who manages the Folder, a `Category` and a reason, and goes through the database's `purge_trashed_document` and `purge_trashed_version`, called nowhere else; `src/jobs/remove_files.rs` then removes the files on the worker. A table that gains rows about a Document or Version must be emptied by those two functions too.
- `src/document_types.rs`: Document types and their fields (W2.3, D-153): the 22 presets each company gets, a type's fields and the values filing stores (`values`), and every change from the Document types page, each with its Activity log entry. A preset, or a type or field in use, is retired, never deleted; the database holds the names, aliases, limits and value shapes too.
- `src/details.rs`: a Document's details (W2.5, D-156): the standard details (document date, reference, amount with currency, expiry date, event date, and since W2.6 the paper original and sensitivity label) as filing and editing check them (`Standard`), a Document's details for someone who can View it (`of`), and every change after filing (`change`), each one Activity log entry with the old and new values of what changed. The database counts the changes; a save from an older page is refused. `details::today()` is the day in Manila; a Document has expired from the day after its expiry date, worked out when read and never stored.
- `src/sensitivity.rs`: sensitivity labels (W2.6, D-157) and the Folder each suggests when filing. A label never decides access: nothing in `src/access.rs` may read it but the list's filter. A suggestion is given only to someone who can file into the Folder (`suggested`), and its name only to an admin who may know it (`choices`, `suggestions`).
- `src/document_list.rs`: a Folder's list of Documents (W2.5, W2.13): its filters, order and pages, and `Asked`, which reads them from the Folders page's address and drops what does not fit (`fitted`). The query is `access::Gate::documents`; a row's `waiting_draft` is only ever set for Contribute and above (D-158), so keep anything about Drafts behind the same check.
- `src/saved_filters.rs`: saved filters of the Folder list (W2.12, D-160): the built-in ones, and those people save, private until shared with the company. One keeps an `Asked`, never a Folder or a result, and its count is `document_list::count`, the list's own total for its viewer: never count any other way. A private one is a 404 to everyone else, an admin included; a shared one changes only by its owner or an admin. The Activity log never says what one looks for (D-060). A new filter goes in `Asked` (`fitting`, `filter`) and in `Gate::documents`, and can then be saved with no other change.
- `src/contacts.rs`: Contacts (W6.1, D-163): everyone with `use` sees them, whoever can file somewhere (`contacts::may_change`) adds and changes them, admins delete, restore and import. A person's TIN is sensitive personal information: it leaves here only for someone who may change Contacts, and a search by TIN skips it for everyone else, so read Contacts only through this module. Every change is one Activity log entry; a save from an older page is refused. `src/contact_import.rs`: the CSV import: `check` and `import` read the file the same way, and `import` adds everything or nothing. `src/tin.rs`: how a TIN is read, kept and written; use it for every TIN.
- `src/projects.rs`: Projects (W6.2, D-164): seen and changed by the same people as Contacts, with at most one main Contact, a status and a code no two of a company share. `projects::word` is what the company calls them (Matter, Case, or its own): say it on any screen and in any sentence that names them, and never write "Project" there (`useProjectWord` in `resources/js/components/project-parts.tsx`; `Names::projects` in the Activity log's words). A form that asks for a Contact uses `resources/js/components/contact-picker.tsx`. `src/forms.rs`: the rules for typed text and what one save changed, shared with Contacts.
- `src/invitations.rs`: invitations (W1.4): sending, re-sending, cancelling and accepting; only a hash of each link's token is stored.
- `src/mfa.rs`: authenticator-app codes. `src/passkeys.rs`: passkeys (webauthn-rs). `src/recovery.rs`: recovery codes. `src/factors.rs`: an admin's reset of a member's two-step sign-in (W1.6). `src/mail.rs`: mail. `src/storage.rs`: S3 clients.
- `src/testing.rs`: test application and fixtures.
- `database/migrations/` and `database/sql/`: forward-only migrations; our tables are created in SQL.
- `resources/js/`: pages, components (shadcn/ui in `components/ui/`), layouts, lib.
- `tests/`: feature and database tests (`#[laravel::test]`).
- `scripts/`: the checks (`check.sh` and the scripts it calls).
- `docs/`: not part of the framework's layout; the plan (`docs/planning/`) and the spike record (`docs/spike/`).

## Commands

- Everything CI runs: `scripts/check.sh` (`--fast` skips the dependency audits and Semgrep).
- Proof that each check can fail: `scripts/check-the-checks.sh`.
- Tests: `cargo test --locked` (one file: `--test tenancy`). They need PostgreSQL, and the upload tests need the S3-compatible server; see `README.md`.
- Rust: `cargo fmt`, `cargo clippy --locked --all-targets -- -D warnings`.
- Front end: `npm run typecheck`, `npm test` (unit tests), `npm run lint` (oxlint), `npx vite build`.
- App commands: `cargo run -- <command>`, for example `cargo run -- migrate` or `cargo run -- route:list`.

## Rules

- **Read the installed framework docs** before using a framework API: `node .agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs` prints their folder. Never guess from Laravel (PHP) or other Rust frameworks.
- **Company isolation comes first.** Load the `recordant-company-isolation` skill for any change to company data, routes, jobs, migrations or tables. In short:
  - company queries only via `db::query!(tx, ...)` in `tenancy::within`;
  - ULID keys;
  - another company's record is a 404;
  - new company tables get forced row-level security;
  - every route has a line in the isolation sweep (`tests/isolation.rs`), with the ability it needs;
  - handlers find the company through `abilities::require`, never `tenancy::current_company`.
- **Tests run as a database superuser**, which skips row-level security. Prove refusals as the app role and check them by reason. Test with two companies, and show that each new test fails when the code it guards is broken. `TESTING.md` is the full guide.
- **Never weaken a check to get green**: no lowered coverage floor, no `#[ignore]` without a reason, no disabled lint or Semgrep rule, no loosened schema expectation. Fix the cause.
- **Migrations are never edited once committed.** Write a new one.
- Keep handlers lean and resource-oriented, and follow the pattern of sibling files. Comments explain *why* and name the decision or work item (`D-104`, `W1.2`).
- Upgrades follow `UPGRADING.md`; dependencies are pinned on purpose.
- **Brainstorming and discussion go through the grilling skills** (`grill-me`, `grill-with-docs`, `grilling`, `domain-modeling`). Look facts up yourself; put decisions to the owner, one numbered question at a time with a recommended answer; build nothing until the owner confirms. In Recordant the glossary is `docs/planning/GLOSSARY.md`, and decisions are D-numbered entries in `docs/planning/DECISION-LOG.md`, not `docs/adr/`.
- **UI and UX work goes through `impeccable`**: read `PRODUCT.md` and `DESIGN.md` at the root, and `reference/craft-floor.md` before any UI edit. Its launcher scripts are not vendored, so follow its "Launcher unavailable" path.

## Skills

Load the relevant skill from `.agents/skills/` (Claude Code finds them through the root `.claude/skills/`):

- `recordant-company-isolation`: the company guard, row-level security, ULIDs, 404s, isolation tests.
- `writing-laravel-rust-apps`: framework docs, structure, handlers, style.
- `database-and-models`: queries, migrations, keys, models.
- `validation-and-input`: input and query structs, validation.
- `auth-and-authorization`: sign-in, MFA, sessions, roles, policies.
- `queues-and-workflows`: jobs, the scanning worker, workflows, events, schedules.
- `testing-laravel-rust-apps`: tests that can fail, isolation tests, fakes, time travel.
- `inertia-frontend`: pages, forms, props, front-end checks.
- `upgrading-laravel-rust`: moving to a new `laravel-rust` release.
- `grill-me`: start a grilling session about a plan or idea (invoked by name: `/grill-me`).
- `grill-with-docs`: the same, also keeping the glossary and decisions up to date (`/grill-with-docs`).
- `grilling`: questions one decision at a time, each with a recommended answer, until we share an understanding.
- `domain-modeling`: the glossary and decision records.
- `impeccable`: UI and UX design: the design system, pages, critique and polish.

`.agents/skills/README.md` says where they come from and how they differ from the framework template.
