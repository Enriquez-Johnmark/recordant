# Framework spike (D-122)

`recordant/` is the Stage 0 spike: a small working app on **Laravel for Rust 0.3.0** with **Inertia v3, React, TypeScript, Tailwind CSS v4 and shadcn/ui** (D-129), on **PostgreSQL** (D-121). It tests the six criteria in D-122. The results are in [report/SPIKE-REPORT.md](report/SPIKE-REPORT.md).

It is proof code, allowed as the first Phase 13 step (MASTER-PLAN ground rules), not the start of production code. Stage 1 may reuse parts of it after review.

## What you need

- Rust 1.99 or newer (`rustup update stable`)
- Node 22 or newer
- PostgreSQL 16 or newer, with a user that may create databases (the tests make one copy per parallel test)
- An S3-compatible server for the upload tests and the browser check. The spike used [moto](https://github.com/getmoto/moto) (`pip install "moto[server]"`); MinIO or real S3 also work.

## Run it

```bash
cd spike/recordant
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
cargo test
```

28 tests: tenancy and database guards (9), sign-in and MFA (9), uploads (5, which need the S3 server on port 9000 and skip with a message without it), Inbox filing (4) and the home page (1).

Before pushing, run every CI check the same way CI does (formatting, lints, tests with storage required, type check, build, dependency and advisory scans). It needs `cargo-deny` and `cargo-audit` (`cargo install --locked cargo-deny cargo-audit`):

```bash
scripts/check.sh
```

CI runs the same checks on every push to `main` ([`.github/workflows/spike-ci.yml`](../.github/workflows/spike-ci.yml)).

The browser check runs the whole flow (sign in, enrol MFA, upload with a dropped connection and a resume, scan on the worker, file, next item). It needs the web server, the worker, storage and the demo data:

```bash
./target/debug/recordant migrate:fresh
psql postgres://recordant:recordant@127.0.0.1/recordant -v password_hash="$(node -e "console.log(require('bcryptjs').hashSync('correct horse battery', 10))")" -f scripts/demo-seed.sql
node tests/browser/inbox-flow.cjs /tmp/recordant-shots
```

The demo sign-in is `demo@acme.test` with the password `correct horse battery`.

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
| `tests/` | Rust tests; `tests/browser/` holds the browser check |
