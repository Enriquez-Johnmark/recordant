# Upgrading the framework, toolchain and dependencies

Upgrades are where working code breaks without anyone touching it. So every upgrade follows the same steps, in its own small commit, with every check run (W0.8, RK-86, D-133).

## Rules for every upgrade

1. **One thing at a time.** One framework release, one toolchain version, or one group of related packages per commit. Never mix an upgrade with a feature or a fix.
2. **Read the release notes first.** Look for breaking changes, security fixes and changed defaults. Note anything that touches sign-in, sessions, the database, storage, queues or encryption.
3. **Run everything:** `scripts/check.sh`, the browser check (`node tests/browser/inbox-flow.cjs`, see README), and `scripts/check-the-checks.sh` when a check tool changed.
4. **The commit message says** what changed, from which version to which, and what the release notes said that matters to us.
5. **If anything fails, the upgrade waits.** Do not loosen a check, lower a coverage floor or switch off a test to get an upgrade through.

## Laravel for Rust (`laravel-rust`)

Pinned exactly (`=0.3.0` in `Cargo.toml`, D-122, D-133), because a pre-1.0 framework may change behaviour in any release.

1. Read every release's notes between our version and the target. Move **one release at a time**.
2. Change the pin in `Cargo.toml`, then `cargo update -p laravel-rust --precise <version>`.
3. Compare the framework's own guides that we rely on (`docs/testing.md`, authentication, sessions, Inertia, queues, migrations) with the previous version's. Our tests use its test tools (TESTING.md); a changed default there can hide a real change.
4. Check the generated defaults we copied: `src/testing.rs` and the framework migrations (users, sessions, cache, queue). New framework columns must still pass `tests/schema.rs` (time zones, rights).
5. Run `scripts/check.sh` and the browser check.

## Rust toolchain

Pinned in `rust-toolchain.toml`. Change the channel in its own commit. New compiler and Clippy releases add lints: fix the code, do not allow the lint, unless the lint is wrong for us and a comment says why.

## Rust crates

- `cargo update` in its own commit, or `cargo update -p <crate>` for one crate.
- `cargo deny --locked check` and `cargo audit --deny warnings` must pass. A new licence needs a decision before it is added to `deny.toml` (D-051: no AGPL or GPL).
- A yanked crate fails `cargo deny`. Update past it; do not ignore it.
- New crates need a reason in the commit message.

## npm packages

- `npm outdated` to see what is behind. Update one major version at a time, in its own commit.
- `npm audit --audit-level=high` and `npm audit signatures` must pass: every package must carry a valid registry signature.
- TypeScript is on version 7. `typescript-eslint` does not support it yet, which is why linting uses oxlint (ROADMAP Q7). Revisit when it does.
- oxlint is pinned exactly. Its new versions add rules; fix what they find.

## GitHub Actions

Every action is pinned to a full commit SHA, with the version in a comment. To upgrade one:

```bash
git ls-remote --tags https://github.com/<owner>/<action> 'v<version>' 'v<version>^{}'
```

Use the commit SHA: the `^{}` line when the tag is annotated, otherwise the only line. Read the action's release notes, update the SHA and the comment, and watch the next CI run.

## Check tools

Semgrep (`semgrep==…` in CI), cargo-deny, cargo-audit, cargo-llvm-cov and moto are pinned in `.github/workflows/ci.yml`. After upgrading one, run `scripts/check-the-checks.sh`: it proves each check still fails on a planted break.

## Container images

Every image is named by its digest: Debian's in `containers/*/Dockerfile`, ClamAV's in `scripts/clamav.sh`, Grype's in `scripts/check-images.py`, and PostgreSQL's for the tests in `.github/workflows/`. To see today's digest:

```bash
docker buildx imagetools inspect debian:trixie-slim --format '{{.Manifest.Digest}}'
```

`scripts/check-images.py` then says what is known of the new one (D-258). When it fails, take the version with the fix. Accept a finding only when there is none to take, or when what is weak is never reached: write that reason in `ACCEPTED`, with a day at most 90 days away. Never accept one without knowing which of the two it is.

## PostgreSQL

CI runs PostgreSQL 16. A major version upgrade is its own work item: run the suite, the managed PostgreSQL check and a restore check against the new version first (Q5, Q8).
