---
name: upgrading-laravel-rust
description: Upgrades Recordant's pinned laravel-rust version deliberately - reads the new release's bundled upgrade guide, applies every applicable change, keeps the exact pin, re-syncs these agent skills, and runs every check. Use when asked to upgrade, update or bump Laravel for Rust / laravel-rust.
---

# Upgrading Laravel for Rust in Recordant

Adapted from the Laravel for Rust starter template's skill (see `../README.md`). `app/UPGRADING.md` is the project procedure and wins over this summary. Framework upgrades are deliberate, never automatic (RK-86).

## 1. Record the current version

```sh
cargo pkgid laravel-rust
```

## 2. Change the pin

**In Recordant:** the dependency is pinned exactly (`laravel-rust = { version = "=0.3.0", ... }`). Change the exact version to the target, for example `=0.4.0`. Never loosen it to a range. Keep the `features` list. Then:

```sh
cargo update -p laravel-rust
cargo pkgid laravel-rust
```

## 3. Read the new release's upgrade guide

```sh
node .agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs
```

Read `<docs>/upgrade.md` in full **after** the lockfile changes, so you read the new release's guide.

## 4. Apply every applicable change, oldest first

For each version section newer than the starting version:
- search `src/`, `database/`, `tests/`, `Cargo.toml` and `.env.example` for the changed APIs;
- apply each change;
- note any behaviour or default change that production configuration must reflect.

## 5. Re-sync these skills

Compare these skills with the starter template's `.agents/skills/` at the matching release (`app/.agents/skills/README.md` says how). Bring in new framework advice, keep every **In Recordant:** rule, and record the template commit you compared against.

## 6. Verify everything

```sh
scripts/check.sh
scripts/check-the-checks.sh
```

The first must pass. The second proves each check still catches its planted break under the new version. Fix causes, never checks.

## 7. Report

Report:
- the old and new versions;
- each change that applied and the files touched;
- configuration to review;
- check results.

Record the upgrade in `docs/planning/DECISION-LOG.md` if behaviour changed.
