# Recordant app

The Recordant application: **Laravel for Rust 0.3.0** (pinned `=0.3.0`, D-133) with **Inertia v3, React, TypeScript, Tailwind CSS v4 and shadcn/ui** (D-129), on **PostgreSQL** (D-121).

It started as the Stage 0 spike (D-122) and moved here in W0.8 as the production skeleton. Stage 1 builds on it. What the spike proved is in [spike/report/SPIKE-REPORT.md](docs/spike/report/SPIKE-REPORT.md). The plan is in [planning/ROADMAP.md](docs/planning/ROADMAP.md).

## What you need

- Rust 1.100.1 (pinned in `rust-toolchain.toml`; `rustup` installs it on first use)
- Node 22 or newer
- PostgreSQL 16 or newer, with a user that may create databases (the tests make one copy per parallel test)
- An S3-compatible server for the upload tests and the browser check. Local development uses [moto](https://github.com/getmoto/moto) (`pip install "moto[server]"`); MinIO or real S3 also work.
- For `scripts/check.sh`: `cargo install --locked cargo-deny cargo-audit cargo-llvm-cov`, `pip install semgrep==1.189.0`, `psql`, and Python 3

## Run it

```bash
cd app
cp .env.example .env
cp .env.worker.example .env.worker
npm install
npm run build
cargo build
./target/debug/recordant key:generate
./target/debug/recordant migrate
```

Start storage and create the buckets:

```bash
moto_server -H 127.0.0.1 -p 9000 &
python3 scripts/s3-setup.py
```

Run the web server and, separately, the worker with its own environment:

```bash
./target/debug/recordant serve
```

```bash
(set -a; . ./.env.worker; set +a; ./target/debug/recordant queue:work --queue=scan)
```

The web server's `.env` has keys for the quarantine bucket only. The worker's `.env.worker` adds the documents bucket keys, so only the worker can write checked files.

## Database roles outside development

In development the migrations create the roles they need, because the development user may create roles. Every other environment is set up once by an administrator, then migrated by an ordinary owner, and the app logs in as `recordant_app` (W1.2):

```bash
psql "$ADMIN_URL" -v owner=recordant_owner -v database=recordant -f database/provision.sql
```

```bash
psql "$ADMIN_URL" -c '\password recordant_app'
```

Run `migrate` with `DATABASE_URL` set to the owner, then set the web server's and the worker's `DATABASE_URL` to `recordant_app`. Before starting them, check that the login cannot escape row-level security; it fails, and says why, for a superuser, a login that can bypass row-level security or create roles or databases, a member of another role, or a login that owns anything:

```bash
./target/debug/recordant db:check-login
```

`scripts/check-managed-postgres.sh` runs this whole sequence on every CI run.

## Test it

```bash
REQUIRE_STORAGE=1 cargo test --locked
```

62 tests: the route sweep across two companies (2), company isolation and database guards (13), the schema read from PostgreSQL's catalog (7), sign-in and MFA (21), uploads (6), the Inbox (5), the scan job (1), the database login check (4), time zones (2) and the home page (1), plus 5 front-end unit tests (`npm test`); [TESTING.md](TESTING.md) says what each file proves. With `REQUIRE_STORAGE=1` a missing S3 server is a failure, not a skip. CI always sets it.

Before every push, run every CI check the same way CI does (formatting, lints, tests with storage required, type check, build, dependency and advisory scans). It stops at the first failure:

```bash
scripts/check.sh
```

`scripts/check.sh --fast` leaves out the dependency and advisory scans.

CI runs the same checks on every push to `main`, on pull requests, weekly and on demand: [`.github/workflows/ci.yml`](../.github/workflows/ci.yml). How we write tests with Laravel for Rust, and what each kind of change must prove, is in [TESTING.md](TESTING.md). The quality rules are in [ROADMAP.md §13](docs/planning/ROADMAP.md#13-quality-and-verification-track).

The browser check runs the whole flow (sign in, enrol MFA, upload with a dropped connection and a resume, scan on the worker, file, next item). It needs the web server, the worker, storage and the demo data:

```bash
./target/debug/recordant migrate:fresh
psql postgres://recordant:recordant@127.0.0.1/recordant -v password_hash="$(node -e "console.log(require('bcryptjs').hashSync('correct horse battery', 10))")" -f scripts/demo-seed.sql
node tests/browser/inbox-flow.cjs /tmp/recordant-shots
```

The demo sign-in is `demo@acme.test` with the password `correct horse battery`. It is for local use only.

## Where things are

| Path | What |
|---|---|
| `src/tenancy.rs` | The company guard: `tenancy::within(company, ...)` sets the company for one transaction and drops to the restricted role |
| `database/sql/` | Tables, forced row-level security, write-once triggers, roles and grants (`0004_ulid_keys.sql` is the current table shape; `0005_fail_closed.sql` makes a missing company an error) |
| `database/provision.sql` | Roles and database an administrator creates once per environment |
| `src/console/database_login.rs` | `db:check-login`: refuses a database login that could escape isolation |
| `src/mfa.rs`, `src/http/handlers/auth.rs` | Two-step sign-in with an authenticator app |
| `src/storage.rs`, `src/http/handlers/uploads.rs` | Two buckets with separate keys; resumable multipart upload |
| `src/jobs/scan_upload.rs` | The worker's job: hash, check the real file type, move to the documents bucket, record |
| `resources/js/lib/uploader.ts` | Browser side of the resumable upload |
| `resources/js/pages/Inbox.tsx`, `resources/js/components/filing-panel.tsx` | The Inbox and the filing panel |
| `tests/` | Rust tests (see [TESTING.md](TESTING.md)); `tests/browser/` holds the browser check |
| `AGENTS.md`, `.agents/skills/` | Instructions and skills for coding agents; Claude Code finds the skills through the root `.claude/skills/` ([.agents/skills/README.md](.agents/skills/README.md)) |
| `scripts/check.sh` | Every CI check, run locally before a push |
| `deny.toml` | Licence, source and advisory rules for `cargo deny` |
