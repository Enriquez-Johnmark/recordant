# Recordant app

The Recordant application: **Laravel for Rust 0.3.0** (pinned `=0.3.0`, D-133) with **Inertia v3, React, TypeScript, Tailwind CSS v4 and shadcn/ui** (D-129), on **PostgreSQL** (D-121).

It started as the Stage 0 spike (D-122) and moved here in W0.8 as the production skeleton. Stage 1 builds on it. What the spike proved is in [spike/report/SPIKE-REPORT.md](../spike/report/SPIKE-REPORT.md). The plan is in [planning/ROADMAP.md](../planning/ROADMAP.md).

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

## Test it

```bash
REQUIRE_STORAGE=1 cargo test --locked
```

28 tests: tenancy and database guards (9), sign-in and MFA (9), uploads (5), Inbox filing (4) and the home page (1). With `REQUIRE_STORAGE=1` a missing S3 server is a failure, not a skip. CI always sets it.

Before every push, run every CI check the same way CI does (formatting, lints, tests with storage required, type check, build, dependency and advisory scans). It stops at the first failure:

```bash
scripts/check.sh
```

`scripts/check.sh --fast` leaves out the dependency and advisory scans.

CI runs the same checks on every push to `main`, on pull requests, weekly and on demand: [`.github/workflows/ci.yml`](../.github/workflows/ci.yml). How we write tests with Laravel for Rust, and what each kind of change must prove, is in [TESTING.md](TESTING.md). The quality rules are in [ROADMAP.md §13](../planning/ROADMAP.md#13-quality-and-verification-track).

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
| `database/sql/0002_tenancy.sql` | Tables, forced row-level security, write-once triggers, roles and grants |
| `src/mfa.rs`, `src/http/handlers/auth.rs` | Two-step sign-in with an authenticator app |
| `src/storage.rs`, `src/http/handlers/uploads.rs` | Two buckets with separate keys; resumable multipart upload |
| `src/jobs/scan_upload.rs` | The worker's job: hash, check the real file type, move to the documents bucket, record |
| `resources/js/lib/uploader.ts` | Browser side of the resumable upload |
| `resources/js/pages/Inbox.tsx`, `resources/js/components/filing-panel.tsx` | The Inbox and the filing panel |
| `tests/` | Rust tests (see [TESTING.md](TESTING.md)); `tests/browser/` holds the browser check |
| `scripts/check.sh` | Every CI check, run locally before a push |
| `deny.toml` | Licence, source and advisory rules for `cargo deny` |
