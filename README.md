# Recordant

**Recordant** is a document management system for Philippine organisations that run on paper: accounting firms, law firms, construction, government offices, clinics, schools and other paper-heavy offices. It turns scans and files into organised, searchable, access-controlled records with a full activity log. Recordant Memory adds a second layer: it remembers what documents say and when each thing was true.

This repository is the application, in the Laravel for Rust layout (D-136), with the plan in `docs/planning/` and the record of the framework spike in `docs/spike/`. The product name was chosen in D-132; it replaced the working name Masinop (D-118). Recordant is a **standalone product** (D-115). It is not an Officetul module.

| | |
|---|---|
| **Stack** | Laravel for Rust (`laravel-rust =0.3.0`), Inertia with React 19 and TypeScript, Tailwind CSS 4, shadcn/ui, PostgreSQL 16 (D-116, D-121, D-129) |
| **Where we are** | **Gate 0 passed:** the framework spike passes all six criteria and the owner chose to go on with Laravel for Rust (D-133). The spike code is now the app. **Built:** accounts and companies, Documents with Versions and Folders, the Inbox with its checks and previews, search, the Activity log, Contacts and Projects, and much of what comes later, such as approvals, retention, the client portal and the public API. All of it runs on free tools (D-187): **nothing runs on AWS yet**, and no company uses it. What waits for hosting, the lawyer, the tax adviser or a client says so in [ROADMAP.md](docs/planning/ROADMAP.md), which has the state of every work item. Every push runs CI: 1,445 Rust tests and 311 front-end unit tests, schema and privilege checks, coverage floors, linting, CodeQL, Semgrep and dependency checks, and each check is proven able to fail ([ROADMAP.md §13](docs/planning/ROADMAP.md#13-quality-and-verification-track), [TESTING.md](TESTING.md)) |
| **Scope** | 222 features in 17 stages, from zero to final ([FEATURES.md](docs/planning/FEATURES.md), D-126) |
| **Work plan** | 160 work items with acceptance criteria, gates and dependencies ([ROADMAP.md](docs/planning/ROADMAP.md)) |
| **Dates** | None. Progress is tracked by stage and gate (D-123) |

## Start here

| If you want to… | Read |
|---|---|
| See the work items, gates and what to build next | [planning/ROADMAP.md](docs/planning/ROADMAP.md) |
| See who is building what now, and how the sessions work together | [TEAMWORK.md](docs/TEAMWORK.md) and the [GitHub issues](https://github.com/Enriquez-Johnmark/recordant/issues) |
| See every feature Recordant will have, zero to final | [planning/FEATURES.md](docs/planning/FEATURES.md) |
| See the framework spike results | [spike/report/SPIKE-REPORT.md](docs/spike/report/SPIKE-REPORT.md) |
| Run and test the app | [Run it](#run-it) and [Test it](#test-it) below |
| See how we test and verify before anything ships | [ROADMAP.md §13](docs/planning/ROADMAP.md#13-quality-and-verification-track), the [CI workflow](.github/workflows/ci.yml) and [scripts/check.sh](scripts/check.sh) |
| See what has been decided | [planning/DECISION-LOG.md](docs/planning/DECISION-LOG.md) |
| See what is still unanswered | [planning/OPEN-QUESTIONS.md](docs/planning/OPEN-QUESTIONS.md) |
| Understand the architecture | [planning/sections/20-architecture-proposal.md](docs/planning/sections/20-architecture-proposal.md) and [planning/docs/adr/](docs/planning/docs/adr/) |
| Understand Recordant Memory | [ADR 0009](docs/planning/docs/adr/0009-document-memory-built-into-recordant.md) and [FEATURES.md, Stage 14](docs/planning/FEATURES.md#recordant-memory-the-kronomind-design-built-in-rust) |
| Check what a word means (Document, Version, Official version, Fact…) | [planning/GLOSSARY.md](docs/planning/GLOSSARY.md) |
| See what we know, assume and don't know | [planning/PROJECT-CONTEXT.md](docs/planning/PROJECT-CONTEXT.md) |
| See the phases and approval gates of the planning work | [planning/MASTER-PLAN.md](docs/planning/MASTER-PLAN.md) |
| See which section is being discussed | [planning/DISCUSSION-TRACKER.md](docs/planning/DISCUSSION-TRACKER.md) |
| See what changed when the product became standalone | [planning/REPLAN-STANDALONE.md](docs/planning/REPLAN-STANDALONE.md) |
| See the screen sketches | [planning/design/](docs/planning/design/README.md) |
| Find research notes or check a citation | [planning/RESEARCH-INDEX.md](docs/planning/RESEARCH-INDEX.md), [planning/sources/SOURCE-REGISTER.md](docs/planning/sources/SOURCE-REGISTER.md) |

## What you need

- Rust 1.100.1 (pinned in `rust-toolchain.toml`; `rustup` installs it on first use)
- Node 22 or newer
- PostgreSQL 16 or newer, with a user of your own that is a superuser, on your machine only: the migrations make roles, the tests make one copy of the database per parallel test, and the demo data is written past row-level security. It also needs `max_locks_per_transaction = 256` in its settings: after a new migration the tests drop every table of several copies at once, which is more than the usual 64 has room for
- For the upload tests and the browser flows, a stand-in for S3: `scripts/storage-server.py`, which runs [moto](https://github.com/getmoto/moto) (`pip install "moto[server]==5.2.7"`, in a virtual environment where the system's own Python refuses it, as on Debian and Ubuntu) with our buckets and holds each key to what it may do, as AWS would.
- Docker, for the tools that open files (W3.4). `scripts/tools-image.sh --tests` makes their images, about 1 GB, and another 1 GB for the one that reads text (W4.1), once and again when `containers/` changes, and fetches the PDF/A validator that the tests ask (W9.5). `scripts/clamav.sh start` runs the virus scanner, which takes about 1 GB of memory, and `scripts/clamav.sh update` gets the signatures of today, once after the first start and again after a week: without a scanner, or with signatures older than 7 days, every file waits in the Inbox (W3.3). To search Facts by meaning as well (W14.18), `scripts/meaning.sh model` makes the model once, which takes 2.3 GB from the internet and 10 GB of memory for some minutes; then `scripts/meaning.sh start` prints the socket for `MEANING_SOCKET`, and it takes 1 GB. Without it Facts are found by their words. On a machine that cannot run it, `scripts/scanner-stand-in.py /tmp/recordant-clamav/socket/clamd.sock` answers in its place and finds nothing but the test virus.
- For `scripts/check.sh`: `cargo install --locked cargo-deny cargo-audit cargo-llvm-cov`, `pip install semgrep==1.189.0 squawk-cli==2.75.0`, `psql`, and Python 3

## Run it

Make the database once, with the user and password that `.env.example` has, and restart PostgreSQL after it for the setting:

```bash
sudo -u postgres psql -c "CREATE ROLE recordant LOGIN SUPERUSER PASSWORD 'recordant'" -c "CREATE DATABASE recordant OWNER recordant" -c "ALTER SYSTEM SET max_locks_per_transaction = 256"
```

Then the app:

```bash
cp .env.example .env
cp .env.worker.example .env.worker
npm install
npm run build
cargo build
./target/debug/recordant key:generate
./target/debug/recordant migrate
```

Start storage. It has the buckets and keys of `scripts/storage_layout.py`, and keeps nothing on disk:

```bash
python3 scripts/storage-server.py &
```

The scan worker signs in to the database as `recordant_worker`, with the few rights its jobs need (W3.5). Give it a password on your machine once:

```bash
psql postgres://recordant:recordant@127.0.0.1/recordant -c "ALTER ROLE recordant_worker LOGIN PASSWORD 'recordant_worker'"
```

Run the web server and, separately, the worker with its own environment and nothing of `.env`:

```bash
./target/debug/recordant serve
```

```bash
scripts/worker.sh
```

It takes the files of an import (W15.4) only when nothing that a person sent is waiting: they have a queue of their own, `scan-later`.

A second worker reads the text of each file, for search (W4.1). It is a process of its own, so that a file someone sends never waits for its checks behind a long scan:

```bash
scripts/worker.sh queue:work --queue=read,read-later
```

A third makes what is shown of each file: pictures of its pages, or its text (W3.6). Without it, or without the images of the file tools, a file is still checked and kept, and has no preview:

```bash
scripts/worker.sh queue:work --queue=pictures,pictures-later
```

Files that were there before get theirs with this command, in the web server's environment; it runs every night too, for those where it failed. `--again` tries once more those that could not be shown, as after a change of the file tools:

```bash
./target/debug/recordant previews:make
```

The web server's `.env` has a key that starts uploads and some that only read, such as a checked file for a download or a page to show (W3.6). The worker's `.env.worker` has the keys that write, so only the worker can add checked files. Both have `UNLOCK_KEY`, under which the password of a file waits for the worker (W14.7). The worker's has no `APP_KEY` and nothing else that opens a session or sends an email (D-189).

Email (password reset links) goes out from its own queue, with the web server's environment:

```bash
./target/debug/recordant queue:work --queue=mail
```

The exports that companies make themselves (W9.6) are made in a queue of their own too, with the web server's environment:

```bash
./target/debug/recordant queue:work --queue=export
```

With `MAIL_MAILER=log` the emails, links included, are written to the mail worker's log.

To sign in the first time, make an account for our own staff. The mail worker's log then has the link to choose its password; after that, make a company on the staff console and invite its first admin, whose link is in the same log:

```bash
./target/debug/recordant staff:create ops@recordant.test "Maria Santos"
```

Or start with a company that has people and a Folder already: the demo data under [Test it](#test-it).

The scheduler runs what happens every night, such as deleting Security log rows older than 2 years (W5.5), and every minute what tells people about a virus and us about files that wait (W3.3, `ALERTS_TO`). In production one cron entry starts it every minute, with the web server's environment; `schedule:list` shows what it runs:

```bash
./target/debug/recordant schedule:run
```

How the servers and queues are, and what is wrong now (W7.6). It ends with an error when something is; [docs/planning/ON-CALL.md](docs/planning/ON-CALL.md) says what to do:

```bash
./target/debug/recordant server:status
```

Before the pilot, and whenever in doubt, list the admins without two-step sign-in (W8.3). It ends with an error if there is one:

```bash
./target/debug/recordant mfa:check
```

When a company requires Google or Microsoft (W15.8) and its accounts there no longer work, nobody of it can sign in to change that. Let its people use their passwords again, once you are sure it is an admin of theirs who asks: call them on a number you had before. Their Activity log says who asked and why:

```bash
./target/debug/recordant company:allow-passwords 01JX... admin@example.com "Moved from Google to Microsoft"
```

When a company asks for all its records (W7.3), export them on the worker, which has the keys of the originals bucket. It reads far more than the worker's own login may: for this one command, set `DATABASE_URL` to the `recordant_app` login (D-189). It needs the company's id, a folder that is empty or not there yet, the email address of the admin who asked, and why. It ends with an error, and names the files, if one is missing or is not the file that was accepted.

No page shows a company's id. With the web app's login:

```bash
psql "$DATABASE_URL" -c "SELECT id, name FROM console_companies()"
```

On a developer's machine, this gives a shell the worker's settings with the web app's database, for this command and the next:

```bash
set -a; . ./.env.worker; DATABASE_URL=postgres://recordant:recordant@127.0.0.1/recordant; set +a
```

```bash
./target/debug/recordant company:export 01JX... /mnt/exports/reyes-law admin@example.com "Leaving on 31 January"
```

When a company's contract has ended and its 30 days are over (W7.3, D-200), delete everything of it, on the worker and with the same login as the export. It writes the certificate of deletion to the file named last, and [docs/planning/EXIT-PROCEDURE.md](docs/planning/EXIT-PROCEDURE.md) has the steps around it:

```bash
./target/debug/recordant company:delete 01JX... "Reyes Law Office" /mnt/exports/reyes-law-certificate.txt
```

## Database roles outside development

In development the migrations create the roles they need, because the development user may create roles. Every other environment is set up once by an administrator, then migrated by an ordinary owner, and the app logs in as `recordant_app` (W1.2), the scan worker as `recordant_worker` (W3.5). The administrator needs the rights to create roles and databases, not superuser, which managed PostgreSQL gives nobody:

```bash
psql "$ADMIN_URL" -v owner=recordant_owner -v database=recordant -f database/provision.sql
```

```bash
psql "$ADMIN_URL" -c '\password recordant_app'
```

```bash
psql "$ADMIN_URL" -c '\password recordant_worker'
```

Run `migrate` with `DATABASE_URL` set to the owner, then set the web server's `DATABASE_URL` to `recordant_app` (its mail worker and the scheduler use the same settings) and the scan worker's to `recordant_worker`. Before starting them, check that the login cannot escape row-level security; it fails, and says why, for a superuser, a login that can bypass row-level security or create roles or databases, a member of another role, or a login that owns anything:

```bash
./target/debug/recordant db:check-login
```

On the scan worker, whose login must not be the web server's:

```bash
./target/debug/recordant db:check-login --worker
```

`scripts/check-managed-postgres.sh` runs this whole sequence on every CI run.

Then check that the server's settings are safe for clients (Q6, D-177). It fails, and names each one that is not, for a developer's settings such as error pages with the code in them, mail written to the log or a database connection without TLS; it never shows a value. The scan worker's own settings are checked with `--worker`, which also refuses the web server's secrets there:

```bash
./target/debug/recordant production:check
```

Set `TRUSTED_PROXIES` to the load balancer's addresses: the sign-in limits and both logs go by the visitor's address, which only those addresses may give.

## Test it

```bash
REQUIRE_STORAGE=1 REQUIRE_TOOLS=1 REQUIRE_ANTIVIRUS=1 cargo test --locked
```

1,445 Rust tests, 311 front-end unit tests (`npm test`) and two `compile_fail` doc examples (`cargo test --doc`): company isolation, access to Folders, sign-in, uploads and the rest, each against companies that look alike. [TESTING.md](TESTING.md) says what each file proves. With `REQUIRE_STORAGE=1` a missing storage server, with `REQUIRE_TOOLS=1` a missing image of the file tools, and with `REQUIRE_ANTIVIRUS=1` a missing virus scanner, is a failure, not a skip. CI always sets all three.

Before every push, run every CI check the same way CI does (formatting, lints, tests with storage required, type check, build, dependency and advisory scans). It stops at the first failure, and needs about 50 GB of free disk, for each file of tests is a program of its own (`rm -rf target/llvm-cov-target` gives most of it back):

```bash
scripts/check.sh
```

`scripts/check.sh --fast` leaves out the dependency and advisory scans.

CI runs the same checks on every push to `main`, on pull requests, weekly and on demand: [`.github/workflows/ci.yml`](.github/workflows/ci.yml). How we write tests with Laravel for Rust, and what each kind of change must prove, is in [TESTING.md](TESTING.md). The quality rules are in [ROADMAP.md §13](docs/planning/ROADMAP.md#13-quality-and-verification-track).

The browser flows play people's whole tasks in Chromium: every `tests/browser/*-flow.cjs`, each on a fresh database with its own web server and scan worker, for about 8 minutes. **It empties the local database.** Stop your own web server first, and have the app and the front end built:

```bash
npx playwright install chromium
```

```bash
scripts/browser-flows.sh
```

Names after it run only those (`scripts/browser-flows.sh inbox contacts`), `FLOWS_DIR` says where screenshots and logs go, and `BROWSER` is `firefox` or `webkit` for another browser (Q7, D-172). GitHub runs them all on every push to `main`: [`.github/workflows/browser.yml`](.github/workflows/browser.yml) (Q7, D-171). What each one does, and how to run it by hand, follows.

One of them, `whole-way`, is the check of Stage 3 (W3.10): a scan, a phone photo and an Office file go from the upload to the Folder with the real virus scanner and the real file tools, each is shown on the way, and the photo is found by what the paper says. The others have stand-ins for those tools, so this one runs only when asked for, once the images are made (`scripts/tools-image.sh`) and the scanner runs with signatures of this week (`scripts/clamav.sh start`, `scripts/clamav.sh update`). It takes 2 minutes:

```bash
REAL_TOOLS=1 scripts/browser-flows.sh whole-way
```

The Inbox check runs the whole flow (sign in, enrol MFA, upload with a dropped connection and a resume, scan on the worker, file, next item). It needs the web server, the worker, storage and the demo data:

```bash
./target/debug/recordant migrate:fresh
psql postgres://recordant:recordant@127.0.0.1/recordant -v password_hash="$(node -e "console.log(require('bcryptjs').hashSync('correct horse battery', 10))")" -f scripts/demo-seed.sql
node tests/browser/inbox-flow.cjs /tmp/recordant-shots
```

The demo sign-in is `demo@acme.test` with the password `correct horse battery`. It is for local use only.

The staff console's browser check signs in as a staff account, then creates, sorts, suspends and reactivates companies, asks for the password again before a suspend (W1.9: it ages its own session's re-entry in the database with `psql`, as ten minutes passing would; set `DATABASE_URL` for another database), and checks the keyboard path and the phone layout. It needs only the web server, with `SESSION_DRIVER=database` as in `.env.example`, on a database with no companies:

```bash
./target/debug/recordant migrate:fresh
./target/debug/recordant staff:create ops@recordant.test "Maria Santos"
psql postgres://recordant:recordant@127.0.0.1/recordant -c "UPDATE users SET password = '$(node -e "console.log(require('bcryptjs').hashSync('correct horse battery', 10))")', email_verified_at = now() WHERE email = 'ops@recordant.test'"
node tests/browser/console-flow.cjs /tmp/recordant-console
```

The Account page's browser check signs the staff account in on two devices, signs the other out, changes the password, and opens the page as the demo user on a phone. It needs the staff account above and the demo seed, on a fresh database (it changes the staff password, so reset before running it again). It waits for the next authenticator step once, so it takes about half a minute:

```bash
psql postgres://recordant:recordant@127.0.0.1/recordant -v password_hash="$(node -e "console.log(require('bcryptjs').hashSync('correct horse battery', 10))")" -f scripts/demo-seed.sql
node tests/browser/account-flow.cjs /tmp/recordant-account
```

The two-step sign-in check (W1.6) enrols an authenticator on the first sign-in, saves the ten recovery codes it shows once (copy, download, the "saved" tick, by keyboard), signs in with one of them, shows it working only once, and opens the codes page on a phone. It needs the staff account of the console check, on a fresh database; it clears the codes with `psql` before the phone pass and waits for the next authenticator step once:

```bash
node tests/browser/two-step-flow.cjs /tmp/recordant-two-step
```

The passkey check (W1.6) uses Chrome's virtual authenticator in place of a phone: the first sign-in adds a passkey, the next one signs in with it, and a failed passkey prompt says so and keeps the other ways. On the Account page it adds a second passkey after a password re-entry, sets up an app, removes each, and shows that the last way in has no Remove. Passkeys belong to a domain name, so it needs the server on `http://localhost:8000` with `APP_URL` set to that address, on a fresh database with the staff account:

```bash
node tests/browser/passkey-flow.cjs /tmp/recordant-passkey
```

The invitations check (W1.4) has staff invite a new company's first admin from the console; she opens the link, chooses a password and sets up two-step sign-in, then invites, re-sends and cancels on the People page; the demo user signs in to join; a used link and a staff address are explained. Only a hash of each link's token is stored, so the check gives each invitation a known token with `psql`, as opening the email would. It needs the staff account of the console check and the demo seed, on a fresh database:

```bash
node tests/browser/invitation-flow.cjs /tmp/recordant-invitations
```

The People check (W7.1) adds a Staff colleague who alone manages a Confidential Board, a Viewer and a third person, with `psql`. The admin gives the Viewer another role by keyboard, her password asked for in between, resets her two-step sign-in, is warned before she deactivates the colleague, finds his open window signed out and his sign-in refused with the reason, and reactivates him. On the Roles page she adds a role from Viewer, meets a taken name, renames it and deletes it; on Company settings she shortens the idle time. Every page is checked for accessibility with axe, and on a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/people-flow.cjs /tmp/recordant-people
```

The related Documents check (W9.2) adds Finance, a Payroll only one Staff colleague opens, a Viewer and three Documents, with `psql`. With the keyboard alone the colleague says from an addendum that it amends the lease, finds it on the lease the other way round, and relates one in Payroll too, which the Viewer never sees; he removes the amendment again. The admin marks Version 2 of the lease Official, and Version 3 says it was based on Version 1. The page is checked for accessibility with axe, and on a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/related-flow.cjs /tmp/recordant-related
```

The security headers check (Q6) opens the sign-in page, then plays a hole in it and another site: a script that is not ours does not run, nothing is sent elsewhere, and our page does not open in a frame. It needs only the web server:

```bash
node tests/browser/headers-flow.cjs
```

The switcher check (W1.5) adds a second company for the demo user with `psql`, then opens the switcher by mouse and by keyboard, confirms a switch with a wrong and then a right code, finds a tab left on the old company reloaded into the new one, and checks the switcher in the phone menu and Stay. It needs the demo seed on a fresh database:

```bash
node tests/browser/switch-flow.cjs /tmp/recordant-switch
```

The Folders check (W2.7) adds Folders, a Staff colleague and two filed Documents with `psql`, then has the demo admin open the Folders page, create a Folder, give a role access, mark a Folder Restricted after typing the password again (it ages the session's re-entry as the console check does), move a Folder, meet a taken name and a Folder that is not empty, and delete an empty one. The colleague then sees only the Folders he can open, at his level, and the page is checked on a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/folder-flow.cjs /tmp/recordant-folders
```

The Folder list check (W2.13) adds Finance with 57 Documents, a Staff colleague who contributes there and a Viewer, with `psql`. The colleague reads the list newest first, sorts it from a header and from "Sort by", filters by type, date and amount, takes a filter away, turns the page and goes Back; the Viewer is told of no Draft. The page and every filter are checked on a phone, each state for accessibility with axe, and the way from the filters to a Document with the keyboard alone. It needs the demo seed on a fresh database:

```bash
node tests/browser/folder-list-flow.cjs /tmp/recordant-folder-list
```

The Search check (W4.6) adds Documents whose files have been read, some of them closed to a Staff colleague, with `psql`. The colleague finds a word in a scan with its page, a TIN without its dashes and "2307" as a type, narrows by type, Folder and date, turns the page and goes Back; a word that is only in a closed file finds nothing, like one that is nowhere, and no address holds what was typed. The page is checked on a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/search-flow.cjs /tmp/recordant-search
```

The templates check (W14.10) has the admin file a Word letter with places in it, and a Staff colleague make a letter for a Contact and a Project from it. The new Draft stands on the Contact's page, and the downloaded file has the right names. A Viewer is offered nothing.

```bash
node tests/browser/templates-flow.cjs /tmp/recordant-templates
```

The line items check (W14.5) sends an invoice to the Inbox, where the number in its QR code comes into the open filing form. On the page of the filed Document its lines are refused, shown again, confirmed and downloaded, and a Viewer sees them only then. What the worker finds is added with `psql`.

```bash
node tests/browser/line-items-flow.cjs /tmp/recordant-lines
```

The unlocking check (W14.7) adds a Document with three files that open only with a password, with `psql`. The demo admin gives a wrong password and then the right one in a dialog that says what it means, downloads the copy and takes it away again; a virus inside closes the second file, and the third has a signature and is not offered. Someone who only reads and downloads gets the copy and none of the rest. It passes with 0 axe violations, on a desktop and a phone:

```bash
node tests/browser/unlocking-flow.cjs /tmp/recordant-unlocking
```

The check of viruses that become known later (W16.8) adds a filed Document and one in the Inbox, and writes down with `psql` what the scan worker would find at night. Both pages say so, and the file and its evidence pack are offered to nobody; once the scanner no longer finds anything, they are back. It passes with 0 axe violations, on a desktop and a phone:

```bash
node tests/browser/viruses-flow.cjs /tmp/recordant-viruses
```

The import check (W15.4) chooses a small folder of old files. The demo admin reads what is wrong with their CSV file before anything is sent, puts it right, sees what will happen, and follows the import until each file is filed where its folder says; an empty file and a program are in the report with the reason. A second import, of a ZIP file, loses its tab halfway and carries on when the same file is chosen again. Another admin sees neither. It passes with 0 axe violations, on a desktop and a phone:

```bash
node tests/browser/import-flow.cjs /tmp/recordant-import
```

The check of the staff console's Search page (W4.7) reads it before anyone searched, with two weeks of counts within the limits, and with one over, on a desktop and a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/search-counts-flow.cjs /tmp/recordant-search-counts
```

The check of the Usage page (W7.2) reads it before any page was read and with a year of months, on a desktop and a phone, and finds the same numbers in the staff console. It needs the demo seed on a fresh database:

```bash
node tests/browser/usage-flow.cjs /tmp/recordant-usage
```

The notifications check (W10.5) has a colleague mark a Version of a Document Official. Whoever sent it sees the number on the next page, on a phone too, reads what happened by opening the page, and turns the emails off; once the Document is in Trash nothing is said of it. It needs the demo seed on a fresh database:

```bash
node tests/browser/notifications-flow.cjs /tmp/recordant-notifications
```

The reminders check (W10.2) sets how many days before their expiry date permits are reminded of, and a lease's review date. After the morning's command both are on the Notifications page, and a permit that was renewed is not. It needs the demo seed on a fresh database:

```bash
node tests/browser/reminders-flow.cjs /tmp/recordant-reminders
```

The comments check (W10.6) has someone comment on a Document and mention two colleagues, by the arrow keys. The one who contributes there reads it from his notifications and answers; the one with View is told nothing, her page says nothing of comments, and the writer is told so. A deleted comment leaves that it was there. It needs the demo seed on a fresh database:

```bash
node tests/browser/comments-flow.cjs /tmp/recordant-comments
```

The requests check (W10.3) has an admin keep a checklist, give it to a Project, see what is missing and ask a colleague for it. He is told, attaches the file from his Requests page, and she is told which Document it is. One who only looks reads how the checklist stands for her, and of no request. It needs the demo seed on a fresh database:

```bash
node tests/browser/requests-flow.cjs /tmp/recordant-requests
```

The approvals check (W10.1) gives Contracts two steps and takes a Draft through both before it is made Official; the next one is rejected with a reason, and then made Official without approval, which the page says also to someone who only looks. It needs the demo seed on a fresh database:

```bash
node tests/browser/approvals-flow.cjs /tmp/recordant-approvals
```

The reports check (W10.7) opens the four reports as an admin, at desktop and phone width, goes from a line to its Document, and takes one away as a CSV after typing the password. One who cannot open the Folder is told of nothing in it, and has no export. It needs the demo seed on a fresh database:

```bash
node tests/browser/reports-flow.cjs /tmp/recordant-reports
```

The legal hold check (W11.2) has an admin put a Folder on hold and find that what is in Trash there can't be deleted, put one more Document and everything of a Contact on it, and release it with the password. Whoever manages the Folder is told nothing of it:

```bash
scripts/browser-flows.sh legal-holds
```

The retention check (W11.1) has an admin say how long contracts are kept, find which are past it and which lack the day it counts from, and keep one longer; Trash tells them what goes before its time, and someone who is no admin reads only until when:

```bash
scripts/browser-flows.sh retention
```

The disposal check (W11.3) has one admin choose what is past its retention and take one out again; another approves with the password, both read the certificate and one downloads it, and a second disposal is cancelled:

```bash
scripts/browser-flows.sh disposals
```

The industry pack check (W13.1) has our staff build a pack and publish it with the password; an admin sees all it adds, leaves one type out and switches it on, renames a type, takes what a second version adds, and switches it off:

```bash
scripts/browser-flows.sh packs
```

The connections check (W15.1) has an admin make a key for the accounting system with the password and see it once; the software adds a Contact with it, and nothing it was not allowed; the Activity log names it, and it stops when the admin ends it. Then someone who is no admin makes their own, and anyone reads what the API has:

```bash
scripts/browser-flows.sh connections
```

The webhooks check (W15.2) has an admin give the accounting system’s address with the password and see the secret once. The check is that software: it takes a test and the news of a new Contact, each signed with the secret and without a name; when it takes nothing the page says so, and the admin stops it:

```bash
scripts/browser-flows.sh webhooks
```

The share link check (W12.1) has an admin say who may share, make a link to a lease for a notary and see it once. The notary opens it without an account and sees its page and no file; a second link asks for its password and gives the file. The Document page says how often each was opened; the first is ended and the setting turned off, and both open nothing:

```bash
scripts/browser-flows.sh sharing
```

The client portal check (W12.2) has an admin invite a client, open the lease Folder to them and ask for this year's permit. The client joins from the email, sees that Folder's one Official Document, downloads it and sends the permit, which waits in the admin's Inbox and fills the request once it is filed. The Activity page says who did what; the admin ends the access, and the portal is empty. It is looked at on a phone too:

```bash
scripts/browser-flows.sh portal
```

The upload links check (W12.3) has an admin turn them on and make one for a client, who opens it without an account and sends three files; one that is too large is refused. In another browser the link opens nothing. The client is done, and it is used up for them too. The files wait in the admin's Inbox with the client's name, and the Activity page says who sent them; a second link is ended:

```bash
scripts/browser-flows.sh upload-links
```

The scan to email check (W10.4) has an admin make the company's address and approve a copier for a colleague's Inbox. Its scan arrives there. One from a copier nobody approved is held until the admin lets it in and approves it; one that only says it is from the first copier can't be approved, and is removed. The Inbox and the Activity page say from which address each came, and the address is replaced and stopped:

```bash
scripts/browser-flows.sh scan-to-email
```

The support access check (W9.1) has our staff ask to be let in, and an admin let them into one Folder. Our staff find that Folder, the search, the Contacts and the Projects, and nothing to change; the Activity log says what they opened; and an admin ends it while they are in. Then an emergency, which a second one of our staff approves:

```bash
node tests/browser/support-flow.cjs /tmp/recordant-support
```

The saved filters check (W2.12) adds Finance with three Documents, a Staff colleague and a Viewer, with `psql`. The colleague opens the built-in filters, saves one of his own, renames it, shares it after reading who will see what, puts another list in its place and deletes it; the Viewer uses the shared one, cannot change it, and keeps one nobody else sees. The page is checked on a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/saved-filters-flow.cjs /tmp/recordant-saved-filters
```

The Document page check (W2.13) adds Finance with a lease that has an Official Version and a Draft, a Staff colleague who contributes there and a Viewer, with `psql`. The colleague opens the lease from the list and reads every Version, the details and the changes made; the admin also reads who opened it; the Viewer gets the Official Version alone, and nothing in her page or its data says there is more. Then he edits the details and his Draft's labels, and the admin marks it Official, withdraws it, restores Version 1, puts a Version in Trash, moves the Document and puts it in Trash. Last he uploads new Versions: a signed PDF arrives as a Draft, a program is refused, and one whose Folder he loses meanwhile is explained in his Inbox. Each state is checked for accessibility with axe, also on a phone, and two of the actions are done with the keyboard alone. It needs the web server and the scan worker, and the demo seed on a fresh database:

```bash
node tests/browser/document-flow.cjs /tmp/recordant-document
```

The Activity page check (W5.4) adds Finance, a Confidential folder the admin cannot open, a Staff colleague and what happened in both, with `psql`. The admin reads who did what, with nothing of the Confidential folder, pages to older entries and back, uses each filter, narrows the list to one Document, and exports it: the password is asked for, the file holds what the page shows, and the export is in the list. The colleague has no such page. The page is checked for accessibility with axe, with the keyboard alone and on a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/activity-flow.cjs /tmp/recordant-activity
```

The Facts check (W14.12) records the rent a lease says and the new one of its amendment, says that it changed, asks what it was on a day, corrects one, ends one and takes one back, sees what the records said before, records what the Document’s type usually says (W14.13), and erases one that names a person, on a desktop and a phone.

The check of signing in with Google or Microsoft (W15.8) follows the button to Google's address, where a stand-in answers, comes back without having signed in, takes an account away on the Account page, and requires Google of everyone: a colleague is signed out at the next click and refused with a password. What a real sign-in leaves behind is written with `psql`.

The Contacts check (W6.1) adds Finance, a Staff colleague who contributes there and a Viewer, with `psql`. The colleague adds a person with the keyboard alone, saves her shop though it has her TIN, and changes her after someone else did; the Viewer sees her without her TIN and cannot find her by it. The admin imports a CSV with mistakes, each told by its row and column, then the corrected one, skipping who is already there; then searches, filters, deletes a Contact and restores it. Every page is checked for accessibility with axe, and on a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/contacts-flow.cjs /tmp/recordant-contacts
```

The Projects check (W6.2) adds the same two people and two Contacts. The colleague adds a Project with the keyboard alone, choosing its Contact by part of the name, is refused a code another one has, closes it and is told when someone else saved first; the Viewer only looks. The admin calls Projects Matters and every page does, filters by status, deletes one and restores it with another code. Every page is checked for accessibility with axe, and on a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/projects-flow.cjs /tmp/recordant-projects
```

The Links check (W6.3) adds the same two people, a lease, two Contacts and a Project, in a company that says Matter for one. The admin adds a Link type, renames one and retires one. The colleague links the lease to a Contact with the keyboard alone, then to a Matter, and files a paper from the Inbox with two Links, the second refused at first; the Viewer only looks, and sees that a Contact was deleted. Every page is checked for accessibility with axe, and on a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/links-flow.cjs /tmp/recordant-links
```

The attaching check (W6.4) adds the same two people, two Folders, a Contact with four Documents, one of them in a Folder only the admin opens, and a Project. The admin gives permits their default Folder. The colleague reads the three he can open, narrows them to one type, and attaches a permit with the keyboard alone, told first what is missing; it is filed with its Link once it is checked. A program named `.pdf` is refused, and a file he may no longer file when the checks finish waits in his Inbox. He attaches one to the Project on a phone, and the Viewer only reads. Every page is checked for accessibility with axe. It needs the scan worker and the demo seed on a fresh database:

```bash
node tests/browser/attaching-flow.cjs /tmp/recordant-attaching
```

The scanning check (W3.9) finds the guide "How to scan paper" from the Inbox with the keyboard alone, and reads it on a computer and on a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/scanning-flow.cjs /tmp/recordant-scanning
```

The scan check (W15.5) opens Scan paper from the Inbox on a phone, photographs pages, has them after the page was closed, and sends them as one PDF. Without a connection the page opens from the phone, in Chromium, and keeps a scan; it goes by itself once there is one, or from the next page that is opened. A colleague who borrows the phone is shown none of it. It needs the scan worker and the demo seed on a fresh database:

```bash
node tests/browser/scan-flow.cjs /tmp/recordant-scan
```

The guide check (W8.8) opens the guide from the sign-in page with the keyboard alone, opens every page of it at phone width, and opens it beside someone's work. It needs `FILIPINO=true` and the demo seed on a fresh database:

```bash
node tests/browser/guide-flow.cjs /tmp/recordant-guide
```

The language check (W15.9) chooses Filipino on the sign-in page, goes through every page of the menu and the Scan page at phone width, and changes back on the Account page. It needs `FILIPINO=true`:

```bash
node tests/browser/language-flow.cjs /tmp/recordant-language
```

The Confidential folders check (W2.8) adds a Staff colleague who alone manages a Personnel Folder, with a Folder and a filed Document inside, with `psql`. He marks it Confidential, confirming in place; the demo admin then finds it only among "Confidential folders you can't open", by name and list with nothing from inside, also on a phone, and adds herself with View, which is logged and queues his email. It needs the demo seed on a fresh database:

```bash
node tests/browser/confidential-flow.cjs /tmp/recordant-confidential
```

The AI help check (W14.1) reads what would be sent and to whom, turns it on with the password and off again, and sees what the company used and that the limit is reached. Nothing is sent. It needs `AI=true` and the demo seed on a fresh database:

```bash
node tests/browser/ai-flow.cjs /tmp/recordant-ai
```

The check of the details AI proposes (W14.2) sends an invoice to the Inbox, has it read with the button, takes some of what was found into the form, links the supplier's Contact and files it; what is filed is what was in the form. It needs `AI=true`, a worker for the queue `ai` that asks the stand-in, and the demo seed on a fresh database, as `scripts/browser-flows.sh ai-details` makes them:

```bash
node tests/browser/ai-details-flow.cjs /tmp/recordant-ai-details
```

The check of the Facts AI proposes (W14.14 to W14.16) files a lease as Official, looks up what is proposed on its page, records one with a change and refuses another, then files its amendment and records the new rent, which ends the old one the day before. It needs the same as the one above, as `scripts/browser-flows.sh ai-facts` makes it:

```bash
node tests/browser/ai-facts-flow.cjs /tmp/recordant-ai-facts
```

The access check (W2.9) adds a Staff colleague who manages Finance through a grant of his own, a Viewer, two filed Documents and a Restricted Folder with a third, with `psql`. He opens "Why can I open this?" by keyboard and reads both ways in, then everyone who can open Finance and how; the Viewer reads why, gets no list of people, and finds nothing of the Restricted Folder anywhere on her page. Both panels are checked on a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/access-flow.cjs /tmp/recordant-access
```

The Trash check (W2.10) adds a Staff colleague who manages Leases, a Viewer, a Document in Trash and one Version of another, with `psql`. The admin restores the Version, then deletes the Document permanently from the keyboard with a category and a reason, her password asked for in between; the colleague may restore and gets no permanent delete; the Viewer gets the page of an empty Trash. The page and its dialog are checked on a phone. It needs the demo seed on a fresh database:

```bash
node tests/browser/trash-flow.cjs /tmp/recordant-trash
```

The searchable copy check (W9.5) adds a filed scan with two Versions with `psql`. The demo admin asks for a copy of the second with the keyboard, sees that it is being made and then ready without loading the page again, and downloads it; the first could not be made and offers another try. What the worker makes is put there by hand. It needs `boto3`, which comes with the storage server:

```bash
scripts/browser-flows.sh searchable-copy
```

The evidence pack check (W11.5) stores a small file with `psql` and `boto3`. The demo admin opens "Evidence pack" on its Version, types their password and saves the ZIP file, which another program opens to compare the file with its SHA-256:

```bash
scripts/browser-flows.sh evidence
```

The personal data check (W11.4) files Documents that name one person with `psql`. The demo admin adds the person as a Contact, finds everything that names them, saves the report, erases the Contact and then the details in the Activity log, after which nothing in the log names them:

```bash
scripts/browser-flows.sh personal-data
```

The export check (W9.6) has the demo admin ask for an export of every record with their password, see it being made and download the ZIP file, which another program opens; then it shows how a failed, a withdrawn and an old one read:

```bash
scripts/browser-flows.sh export
```

The Inbox check sends a signed PDF, told as intact, and the same one with a letter changed, told as not intact (W14.9). The held files check (W3.3) has the demo admin send a file with the test virus, which is refused and says why, and two that cannot be checked completely, which wait under "Held files". They refuse one and accept the other after their password; it is filed, and its Document says "Not fully checked". A new Version is held in the same way, and our staff lets the first one through. It needs the stand-in scanner, which `scripts/browser-flows.sh` starts:

```bash
scripts/browser-flows.sh held-files
```

These have a flow too:

| Flow | What it does |
|---|---|
| `duplicates` | The same file twice in a company (W3.8): the Inbox names the Document that has it to someone who can open it, and says nothing to anyone else |
| `facts` | Facts (W14.12): the rent a lease says, the new one of its amendment, what it was on a day, and correcting, ending, taking back and erasing one |
| `leaving` | A company that leaves (W7.3): the end of its contract, what its people read and can no longer change, undoing it, and the delete |
| `merges` | Two Contacts, and two Projects, that are one (W14.13): merged, read on one page, and undone |
| `preview` | What a file looks like on its Document's page (W3.6), turned by keyboard, and why a damaged one is not shown |
| `processing` | The web server and the scan worker apart (W3.5): each is stopped while the other goes on |
| `sign-in-accounts` | Signing in with Google or Microsoft (W15.8), and a company that requires it, without Google or Microsoft themselves |
| `splitting` | A scan of 20 pages that holds five papers (W14.4), found, checked and split |
| `uploads` | A file of 1 GB over a slow connection that is lost halfway (W3.2), and a photo of an iPhone |

```bash
scripts/browser-flows.sh duplicates facts leaving merges preview processing sign-in-accounts splitting uploads
```

The Document types check (W2.3) adds a Staff colleague with `psql`, then has the demo admin open the Document types page from the sidebar, meet a name another type uses as an alias, add a type with aliases, add a text field and a choice, move a field and change a choice's options, retire a field, retire and restore the type, list what it usually says of a Contact or a Project (W14.13), and delete it once nothing uses it, with every change in the Activity log. The page is checked on a phone, and the colleague has no link and gets a 403. It needs the demo seed on a fresh database:

```bash
node tests/browser/document-types-flow.cjs /tmp/recordant-types
```

Mutation testing changes the critical code on purpose and fails for each change no test notices (Q3, D-173). It needs what the tests need, and takes minutes for each module:

```bash
cargo install cargo-mutants --version 27.1.0 --locked
```

```bash
scripts/mutants.sh access
```

GitHub runs it on what a push changed, and on all of it weekly: [`.github/workflows/mutants.yml`](.github/workflows/mutants.yml).

OWASP ZAP attacks the running app through the browser flows (Q6, D-178). It needs what they need, Java, and [ZAP](https://www.zaproxy.org/download/) 2.17.0 unpacked somewhere; it empties the local database, attacks nothing but `127.0.0.1`, and takes about 1 to 3 minutes for each flow:

```bash
ZAP_HOME=/opt/ZAP_2.17.0 scripts/attack.sh --attack contacts
```

GitHub runs it with every flow, weekly and on demand: [`.github/workflows/attack.yml`](.github/workflows/attack.yml).

## Where things are in the code

| Path | What |
|---|---|
| `src/tenancy.rs` | The company guard: `tenancy::within(company, ...)` sets the company for one transaction and drops to the restricted role |
| `src/sessions.rs` | How long a session lasts: 60 idle minutes (the session lifetime) or the company's shorter idle time, and 12 hours from sign-in (W1.7, D-141) |
| `src/session_store.rs`, `src/http/middleware/session_read.rs` | Where sessions are kept (D-251): a request writes only what it changed, so that those that overlap do not undo each other |
| `resources/js/scan/`, `resources/js/lib/scans.ts`, `public/scan-worker.js`, `src/http/handlers/scan.rs` | Scanning with a phone (W15.5, D-252): the page that opens without a connection, the PDF it makes, what waits on the phone and how it is sent |
| `src/activity.rs` | The Activity log's one writer (W2.4, D-147): typed events (`activity::record`), access entries with the `Logged` receipt that serving a file needs (`activity::record_access`), and reading the log as each person may see it (`activity::read`) |
| `src/activity_words.rs`, `src/activity_list.rs`, `src/http/handlers/activity.rs` | The Activity page (W5.4, D-162): what each entry says, in the same words on a Document's page, on this page and in the CSV; the filters and pages; and the export, which needs `export` and a recent password and is itself logged |
| `src/contacts.rs`, `src/contact_import.rs`, `src/tin.rs`, `src/http/handlers/contacts.rs` | Contacts (W6.1, D-163): the list, each Contact and its history, deleting and restoring, the CSV import that adds everything or nothing, and how a TIN is read and kept; a person's TIN is given only to those who may change Contacts |
| `src/projects.rs`, `src/forms.rs`, `src/http/handlers/projects.rs` | Projects (W6.2, D-164): the list, each Project and its history, deleting and restoring, and the company's own word for them; the rules for typed text that Contacts and Projects share |
| `src/links.rs`, and `links.rs`, `link_types.rs` in `src/http/handlers/` | Links (W6.3, D-179): a Document joined to Contacts and Projects, chosen while filing or on its page, each with a type from the company's own list, and the page where admins keep that list |
| `src/attaching.rs`, `src/http/handlers/files.rs` | Attaching a file on a Contact's or a Project's page (W6.4, D-180): filed directly once it is checked, with its Document type, Folder and Link; the Documents that page lists; and the Folder each type starts with there |
| `src/exports.rs`, `src/zip.rs`, `src/http/handlers/company_export.rs` | The export a company's admin makes themselves (W9.6, D-212): one ZIP file, for whoever asked, for 7 days; withdrawn when something in it is erased |
| `src/export.rs`, `src/csv.rs`, `src/console/company_export.rs` | A company's export (W7.3, D-181): every file and every list in a folder that needs none of our software, each file checked against the SHA-256 it was accepted with; `src/csv.rs` writes the lines of every CSV file we give people |
| `src/relations.rs`, `src/http/handlers/relations.rs` | Related documents (W9.2, D-166): amends, replaces and attachment of, shown on both Documents to someone who can open both |
| `src/members.rs`, `src/roles.rs`, `src/confidential.rs`, `src/company_settings.rs`, and `people.rs`, `roles.rs`, `company_settings.rs` in `src/http/handlers/` | People, roles and company settings (W7.1, D-165): deactivating and reactivating, the company's own roles, who is told when someone is let into a Confidential folder, and the idle time |
| `src/security.rs` | Our Security log's writer (W2.4, D-147): typed events with ids only; the app adds rows but cannot read them |
| `src/trash.rs`, `src/jobs/remove_files.rs` | Trash, permanent delete (W2.10, D-155) and the job that removes the files afterwards |
| `src/details.rs`, `src/document_list.rs` | A Document's details and every change to them (W2.5, D-156), each one Activity log entry; and a Folder's list, filtered and sorted by details |
| `src/sensitivity.rs` | Sensitivity labels and the Folder each suggests when filing (W2.6, D-157); a label never changes anyone's access |
| `src/reentry.rs`, `src/http/handlers/reentry.rs` | Password re-entry (W1.9, D-143): a dangerous action needs the password typed in the last 10 minutes (`reentry::require`); `POST /confirm-password` checks it; role changes take its proof |
| `src/passwords.rs`, `src/lockout.rs` | What a new password must be (12 to 64 characters, not common, not the account, not breached), and the sign-in lockout (per address, per IP address, lifted by a reset) |
| `src/abilities.rs`, `src/roles.rs` | The ability check every company route uses (`abilities::require`), and role changes (admins only, logged with old and new values) |
| `database/sql/` | Tables, forced row-level security, write-once triggers, roles and grants (`0004_ulid_keys.sql` is the current table shape; `0005_fail_closed.sql` makes a missing company an error) |
| `database/provision.sql` | Roles and database an administrator creates once per environment |
| `src/console/database_login.rs` | `db:check-login`: refuses a database login that could escape isolation, and a database that would keep what people type in its log (W4.7) |
| `src/production.rs`, `src/console/production_settings.rs` | `production:check`: names each setting that is not safe for production, and which addresses may say whose request they pass on (Q6, D-177) |
| `src/http/handlers/account.rs` | The Account page at `/account` (W1.7, D-141): the person's signed-in devices, signing out the others, and changing the password; both ask for the current password |
| `src/console/staff.rs`, `src/http/handlers/console.rs` | Our staff: `staff:create <email> <name>` makes a staff account, and the staff console at `/console` lists, creates, suspends and reactivates companies through the console's database functions, without reading document content (W1.1), and invites a new company's first admin (W1.4). Anyone who is not staff gets a 404 there |
| `src/invitations.rs`, `src/http/handlers/people.rs`, `src/http/handlers/invitations.rs` | Invitations (W1.4, D-145): admins invite people by email from the People page (`/people`); the link (`/invitations/{token}`) works once, for 7 days, and lets a new person set a password and go on to two-step setup, or someone with an account sign in and join |
| `src/http/handlers/switching.rs`, `src/http/middleware/company_tabs.rs` | Several companies (W1.5, D-146): the switch step at `/companies/{company}/switch` asks for a fresh passkey or app code before working in another company; every page sends the company it was drawn for, and a request from a tab still on another company is refused |
| `src/mfa.rs`, `src/http/handlers/auth.rs` | Two-step sign-in with an authenticator app |
| `src/storage.rs`, `src/http/handlers/uploads.rs` | Where files are kept and what they are called (W3.1, D-188), with a key for each bucket and role; resumable multipart upload |
| `scripts/storage_layout.py`, `scripts/storage-server.py` | Every bucket, what it keeps and what each key may do; and the stand-in for S3 that holds the keys to it |
| `src/jobs/sweep_storage.rs`, `src/console/storage_sweep.rs` | `storage:sweep [company] [--report-only]`, every night: files in storage that no Version names (W3.1) |
| `src/formats.rs` | What a file really is, and whether we show, only keep or refuse it (W3.4, D-190) |
| `src/antivirus.rs` | Asks the virus scanner about a file; only its "OK" is clean (W3.4) |
| `src/tools.rs` | Runs LibreOffice, Poppler and the others on one file, in a container that can reach nothing (W3.4) |
| `src/jobs/scan_upload.rs` | The worker's job: hash, virus scan, check the real file type, move to the originals bucket, record |
| `src/quarantine.rs`, `src/console/uploads.rs` | What did not pass the checks (W3.3, D-193): held for an admin, refused, or released by us with `upload:release <company> <upload> --reason "…"` |
| `src/splitting.rs`, `scripts/separator-sheet.py` | Splitting one scan that holds several papers, and the sheet to print and put between them (W14.4, D-249) |
| `src/captures.rs`, `src/put_aside.rs` | How each file arrived, and what was taken out of the Inbox without being filed (W3.7, D-247) |
| `src/duplicates.rs` | The same file twice in a company (W3.8, D-194): stored once, and in the Inbox a choice to use the one that is there |
| `src/serving.rs`, `src/previews.rs`, `src/jobs/make_pictures.rs`, `src/console/previews.rs` | Gives a file, or a page of it, to whoever may have it; what is shown of each kind of file, and the job that makes it (W3.6, D-192) |
| `src/reading.rs`, `src/jobs/read_version.rs`, `src/console/text.rs`, `containers/reader/` | Reads the text of every file, page by page, for search (W4.1, D-201): `text:catch-up [company]`, every night, sends what nobody read |
| `src/searchable.rs`, `src/pdfa.rs`, `src/jobs/make_searchable.rs` | The searchable copy of a scan (W9.5, D-213): asked for on the Document page, made on the worker of the page pictures and the words that were read, as PDF/A, and kept as a Derived file; none of a signed PDF |
| `src/personal_data.rs`, `src/http/handlers/personal_data.rs` | What a company holds about one person who asks, and erasing it (W11.4, D-215): the report on the Personal data page and as a CSV file, a Contact erased for good, and the details of chosen Activity log entries |
| `src/templates.rs`, `src/templates/word.rs`, `src/http/handlers/templates.rs` | Making a Document from a template (W14.10, D-217): an ordinary Word Document with places such as `{{contact.name}}`, filled with a Contact’s and a Project’s data by the scan worker and filed as a Draft |
| `src/findings.rs`, `src/findings/`, `src/jobs/look_at_pages.rs`, `src/http/handlers/line_items.rs` | What codes and tables on a page say (W14.5, D-218): the reference number in a QR code or barcode, which the filing form starts with, and the line items of an invoice, which someone confirms or refuses on the Document page |
| `src/unlocking.rs`, `src/jobs/unlock_file.rs` | Unlocking a file that opens only with a password (W14.7, D-219): who gives it, how it reaches the worker and is forgotten, the copy without it and its checks, and what happens when a virus is inside |
| `src/imports.rs`, `src/http/handlers/imports.rs` | Importing up to 10,000 files at once (W15.4, D-220): what will happen and what is wrong, said before anything is sent; the Folders made; each file as an ordinary upload behind people's own; and the report of every file |
| `src/single_sign_on.rs`, `src/http/handlers/single_sign_on.rs` | Signing in with a Google or Microsoft account in place of the password, and a company that requires one of its own organisation (W15.8, D-221) |
| `src/facts.rs`, `src/http/handlers/facts.rs` | Facts (W14.12, D-222): what a Document says of a Contact or a Project, such as the monthly rent, on which days and on which page; recorded by people, never edited, and seen by whoever can open a Document that says it |
| `src/fact_search.rs`, `src/meaning.rs`, `src/console/facts.rs`, `containers/meaning/` | Finds Facts by words and by meaning (W14.18, D-246), in English and Filipino: `facts:read`, every minute, has a model on our own server read the new ones |
| `src/usual_facts.rs` | Which Facts a Document type usually says (W14.13, D-224): a list a company admin keeps on the Document types page, from which a Document's page offers what nobody recorded yet |
| `src/merges.rs` | Merging duplicate Contacts and Projects, and undoing it (W14.13, D-225): nothing moves, so that an undo gives both back what is theirs |
| `src/notifications.rs`, `src/console/notifications.rs` | What others did with the Documents someone took part in (W10.5, D-228): the Notifications page, its number on every page, and `notifications:send`, every minute for who wants an email at once and every morning with `--daily`. An email names no Document |
| `src/reminders.rs` | Reminders (W10.2, D-229): of the day a Document expires, some days before, and of the day to look at it again, written each morning by `notifications:send --daily` |
| `src/comments.rs`, `src/http/handlers/comments.rs` | Comments on a Document and the people they mention (W10.6, D-230): for whoever contributes there, never edited, their text gone for good when deleted |
| `src/requests.rs`, `src/checklists.rs`, `src/http/handlers/requests.rs`, `src/http/handlers/checklists.rs` | Asking a colleague for a Document, filled by the file attached for it, and the Document types a Contact or Project should have (W10.3, D-231) |
| `src/approvals.rs`, `src/http/handlers/approvals.rs` | Who approves the Versions of a Document type before one is Official, step by step (W10.1, D-233) |
| `src/reports.rs`, `src/http/handlers/reports.rs` | Documents by type, what expires, what waits in the Inbox and what a checklist misses, counted for whoever looks, and each as a CSV (W10.7, D-232) |
| `src/holds.rs`, `src/http/handlers/holds.rs`, `src/jobs/hold_files.rs`, `src/console/holds.rs` | Legal hold (W11.2, D-235): what an admin puts on hold is deleted by nobody until it is released, in the database and in storage; `holds:lock [company] [--again]` has the worker lock the files, every 15 minutes |
| `src/disposals.rs`, `src/disposals/certificate.txt`, `src/http/handlers/disposals.rs` | Disposal (W11.3, D-237): what is past its retention, prepared by one admin and approved by another, deleted for good together, and its certificate |
| `src/packs.rs`, `src/packs/builder.rs`, `src/http/handlers/packs.rs`, `src/http/handlers/console_packs.rs` | Industry packs (W13.1, D-238): Document types, Folders and a word for a Project that a company adds in one go, and the console’s builder that our staff write them in |
| `src/webhooks.rs`, `src/console/webhooks.rs` | What a connection's software is told of (W15.2, D-241): written with each change, sent every minute, signed, to an address of the internet |
| `src/sharing.rs`, `src/http/handlers/shared.rs` | Share links (W12.1, D-248): one Official Version for someone without an account, to look at or to download, until a day, with a password if the maker wants one; off until a company's admin says who may make them |
| `src/portal.rs`, `src/http/handlers/portal.rs` | The client portal (W12.2, D-250): people outside a company, whom an admin invites, see the Official Versions in the Folders opened to them and send what they are asked for, which is checked and waits in the Inbox of whoever asked |
| `src/upload_links.rs`, `src/http/handlers/upload_links.rs` | Guest upload links (W12.3, D-254): someone without an account sends files to whoever made the link, once, up to a number and a size; off until a company's admin turns them on |
| `src/ai.rs`, `src/ai/api.rs`, `src/http/handlers/ai.rs`, `src/console/ai.rs` | Asking AI (W14.1, D-259): the one way every feature sends the text of pages, whether a company lets us, what it cost and where it stops. Off until we have an account; tests ask a stand-in. `ai:watch` tells admins of the limit, and `ai:used <year-month>` prints what each company used |
| `src/proposals.rs`, `src/ai/on_page.rs`, `src/jobs/read_details.rs` | The details AI proposes for an item in the Inbox (W14.2, D-262): asked for by whoever files it, held against the page each one is said from, and taken one by one. Nothing is saved but by filing |
| `src/fact_proposals.rs`, `src/jobs/read_facts.rs` | The Facts AI proposes from an Official Version (W14.14 to W14.16, D-263): those its Document type usually says, each with its page and what it would change, until a person records or refuses it |
| `src/scan_mail.rs`, `src/scan_mail/message.rs`, `src/jobs/take_mail.rs`, `src/http/handlers/scan_mail.rs` | Scan-to-email (W10.4, D-256): files that a copier or a person sends to the company's own address; from approved senders, once proven, into an Inbox, and everything else held for an admin. Off until `SCAN_MAIL_DOMAIN` is set |
| `src/connections.rs`, `src/http/handlers/connections.rs`, `src/routes/api.rs`, `src/http/handlers/api/`, `docs/api/openapi.json` | The public API (W15.1, D-240): the keys other software has in a company, in the name of whoever made them, its routes under `/api/v1`, and its description, which is served at `/api/v1/openapi.json` and as a page at `/api-reference` |
| `src/retention.rs`, `src/http/handlers/retention.rs` | Retention (W11.1, D-236): how long the Documents of a type have to be kept, what is past it, and what is kept longer; it deletes nothing |
| `resources/filipino/`, `resources/js/lib/language.ts`, `resources/js/lib/answers.ts`, `src/language.rs`, `scripts/filipino.mjs` | The pages in Filipino (W15.9, D-253): the lists of texts, what the build does with them, and the choice of the browser; off until `FILIPINO` is on |
| `docs/guide/`, `src/guide.rs`, `src/http/handlers/guide.rs`, `resources/js/lib/guide.ts`, `resources/js/pages/guide/` | The guide for the people who use Recordant (W8.8, D-260): one page for each task, at `/guide`, for anyone |
| `src/support.rs`, `src/http/middleware/support.rs`, `src/http/handlers/support_access.rs` | Support access: our staff let in by an admin, or in an emergency by a second one of us, to look and never to change (W9.1, D-234); off until `SUPPORT_ACCESS` is on |
| `src/evidence.rs`, `src/evidence/` | The evidence pack of one Version (W11.5, D-214): the Original file with its SHA-256, its checks, the Document's Activity log and a draft affidavit, as a ZIP file made while it is downloaded. Its words are in the folder, for a lawyer to read |
| `src/search.rs`, `src/search/`, `src/http/handlers/search.rs` | Search (W4.4 to W4.6, D-204): the Documents a person may open whose details, or the text of whose files, hold every word they typed, older Versions too when asked for, and what is in Trash on its page (W9.3). PostgreSQL looks the words up (`database/sql/0060_search.sql`) |
| `src/search/watch.rs`, `src/console/search.rs` | How search does, for us (W4.7, D-205): how many searches a day, how many found nothing or were slow, and `search:measure`, every night, for how much text there is. On the staff console's Search page, beside the limits that would call for a search engine |
| `src/usage.rs` | What a company uses (W7.2, D-207): the storage of its files, each stored file once, and the scanned pages read each month. On the Usage page for its admins; our staff see the same in the console |
| `src/servers.rs`, `src/console/servers.rs`, `src/routes/monitoring.rs` | How our servers are (W7.6, D-208): `server:watch`, every five minutes, writes down each one's disk and clock and tells us of queues nobody works on; `server:status` shows it, `alerts:try` sends a test, and `/health` answers a monitor outside. [ON-CALL.md](docs/planning/ON-CALL.md) says what to do about each alert |
| `infrastructure/`, `scripts/infrastructure.py` | Our AWS set-up as code, and the script that makes it, keeps its keys and puts releases on the servers (W7.7, D-209): [infrastructure/README.md](infrastructure/README.md) |
| `src/fixity.rs`, `src/jobs/check_files.rs`, `src/console/fixity.rs` | Whether each stored file is still what was stored (W5.3, D-196): `fixity:check [company] [--all]` every night, `fixity:watch` every hour, `fixity:report [company]`; [what to do when one is not](docs/planning/FIXITY-PROCEDURE.md) |
| `src/viruses.rs`, `src/jobs/scan_stored.rs`, `src/console/viruses.rs` | Viruses that became known after a file was stored (W16.8, D-257): `viruses:check [company] [--all]` every night shows files to the scanner again, `viruses:report [company]` says where one was found |
| `src/alerts.rs` | The emails to us when files wait, or the virus scanner is silent or has old signatures (W3.3) |
| `src/http/middleware/headers.rs` | What every answer tells the browser to refuse (Q6, D-170): scripts that are not ours, sending to other sites, frames, and keeping a copy |
| `src/console/mod.rs`, `src/console/retention.rs` | What runs every night; `security:copy`, every minute, which copies new Security log rows to storage outside the database, and `security:forget-old`, which deletes those past their 2 years (W5.5, D-168, D-198) |
| `src/chain.rs`, `src/console/activity_chain.rs` | The Activity log's hash chain (W5.1, D-161): the database links each entry to the one before it, and `activity:verify [company]` checks one company's chain, or every company's, names the first entry that was changed, removed or added, and ends with 1 |
| `src/digests.rs` | The daily digest of each company's Activity log (W5.2, D-197): `activity:verify --keep`, every night, compares each chain with the fingerprints kept in locked storage and adds today's |
| `src/stamps.rs` | The time-stamp of an outside authority on each digest (W11.6, D-226, RFC 3161). The authority is `TIMESTAMP_URL`; [ON-CALL.md](docs/planning/ON-CALL.md) says how to check one |
| `src/ledger.rs`, `src/console/restore.rs` | Every permanent delete, kept outside the database (W7.4, D-199): `ledger:copy` every minute, and `restore:finish`, which deletes again what a restore from backup brought back. [docs/planning/RESTORE-PROCEDURE.md](docs/planning/RESTORE-PROCEDURE.md) says when |
| `src/restore_checks.rs`, `src/console/restore_checks.rs`, `infrastructure/server/restore-check.py` | Whether a backup comes back (W7.5, D-255): each month AWS restores the newest copies, and `restore:check` looks at the database and the web server at a sample of the files. We are told when one is not whole and when none was looked at for 40 days |
| `src/leaving.rs`, `src/console/exit.rs`, `src/http/middleware/leaving.rs` | A company that leaves (W7.3, D-200): read-only for 30 days from the end of its contract, then deleted whole with `company:delete`, which writes the certificate; `company:watch`, every day, tells us when that is late |
| `src/saved_filters.rs` | Saved filters of a Folder's list (W2.12, D-160): the built-in ones, and those people save and may share with the company; each viewer gets their own list and count |
| `src/signatures.rs` | Whether a PDF holds a digital signature (W2.11, D-159), and whether it is as it was signed (W14.9, D-227): the worker's job asks when the file arrives, and the answers stay with the Original file |
| `resources/js/lib/uploader.ts`, `uploads.ts` | Browser side of the resumable upload: sending one file, and carrying on by itself on every page |
| `resources/js/pages/Inbox.tsx`, `resources/js/components/filing-panel.tsx` | The Inbox and the filing panel |
| `resources/js/components/reentry-dialog.tsx` | The shared password re-entry dialog (`useReentry`): asks when an action is refused for want of a re-entry, then sends it again |
| `tests/` | Rust tests (see [TESTING.md](TESTING.md)); `tests/browser/` holds the browser flows, run by `scripts/browser-flows.sh` |
| `AGENTS.md`, `.agents/skills/` | Instructions and skills for coding agents; Claude Code finds the skills through `.claude/skills/` ([.agents/skills/README.md](.agents/skills/README.md)) |
| `scripts/check.sh` | Every CI check, run locally before a push |
| `deny.toml` | Licence, source and advisory rules for `cargo deny` |

## Folder layout

```text
recordant/                      (repository root, in the Laravel for Rust layout)
├── README.md                   ← this file
├── AGENTS.md, CLAUDE.md        ← instructions for coding agents (CLAUDE.md imports AGENTS.md)
├── TESTING.md, UPGRADING.md, RELEASING.md ← how we test; how we move to a new framework release; the list for each release
├── Cargo.toml, build.rs        ← the Rust crate (lib `app`, binary `recordant`)
├── package.json, vite.config.ts, tsconfig.json ← the front end
├── src/                        ← Rust code: routes, handlers, middleware, models, jobs, console, the company guard
├── resources/                  ← Inertia React pages, components, styles and the root view
├── database/                   ← migrations, their SQL, and provision.sql
├── tests/                      ← Rust feature and database tests
├── public/, storage/           ← served assets; files the app writes (ignored by Git)
├── infrastructure/             ← our AWS set-up as code, and how a server sets itself up
├── scripts/                    ← check.sh and the checks it runs
├── .agents/skills/             ← agent skills (D-134)
├── .claude/skills/             ← links to .agents/skills/, where Claude Code looks for them
├── .github/                    ← CI, CodeQL and check-the-checks workflows; CODEOWNERS
├── .semgrep/                   ← our Semgrep rules
└── docs/                       ← not part of the framework's layout; our documents
    ├── planning/               ← every plan, decision and research document
    │   ├── ROADMAP.md              ← work items, gates, dependencies and status
    │   ├── LARGE-DATABASE.md       ← how fast the main pages are with 100,000 Documents
    │   ├── SCANNER-TEST-RECORD.md  ← which phones and scanners were tried with the guide
    │   ├── EXIT-PROCEDURE.md       ← what to do when a company leaves
    │   ├── FIXITY-PROCEDURE.md     ← what to do when a stored file is not what was stored
    │   ├── FEATURES.md             ← every feature, zero to final, in 17 build stages (D-126)
    │   ├── DECISION-LOG.md         ← confirmed decisions (D-001 onward)
    │   ├── OCR-BENCHMARK.md        ← how to gather the pages of the OCR benchmark and run it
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
    └── spike/                  ← framework spike record (D-122): README and report with screenshots
```

## How the plan is organised

1. **[FEATURES.md](docs/planning/FEATURES.md)** says *what* Recordant does: every feature, its stage and the decisions behind it.
2. **[ROADMAP.md](docs/planning/ROADMAP.md)** says *how the work is cut and tracked*: work items, acceptance criteria, dependencies, gates, company and legal tasks, research tasks and owner decisions.
3. **[DECISION-LOG.md](docs/planning/DECISION-LOG.md)** records every decision (D-numbers). Other documents cite decisions instead of repeating them.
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
