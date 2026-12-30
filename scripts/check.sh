#!/usr/bin/env bash
# Runs the same checks as CI (.github/workflows/ci.yml), in the same
# order, and stops at the first failure. Run it before every push to main.
#
# Needs: PostgreSQL (DATABASE_URL in .env, a superuser), psql,
# scripts/storage-server.py running, Docker with the image of the file tools
# (scripts/tools-image.sh), and the virus scanner (scripts/clamav.sh start).
# The tests that need them do not skip here: REQUIRE_STORAGE=1,
# REQUIRE_TOOLS=1 and REQUIRE_ANTIVIRUS=1 make a missing one a failure.
#
# Usage: scripts/check.sh            all checks
#        scripts/check.sh --fast     skip the dependency and advisory checks
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n==> %s\n' "$1"; }

step "No test switched off without a reason"
scripts/check-ignored-tests.sh

step "Rust formatting"
cargo fmt --all --check

step "Migrations as an ordinary user (managed PostgreSQL)"
scripts/check-managed-postgres.sh

step "Migrations: locks and changes a running app would feel (squawk)"
scripts/check-migrations.sh

step "Rust lints (warnings are errors)"
cargo clippy --all-targets --locked -- -D warnings

step "Agent skills and instructions (AGENTS.md, .agents/skills, .claude/skills)"
python3 scripts/check-agent-skills.py

step "Acceptance criteria name their tests"
python3 scripts/check-criteria.py

step "Rust tests (storage required), with coverage"
coverage="$(mktemp)"
# Without what a debugger needs, as in CI: for every test program it is more
# than 45 GB, and coverage does not use it.
CARGO_PROFILE_DEV_DEBUG=0 REQUIRE_STORAGE=1 REQUIRE_TOOLS=1 REQUIRE_ANTIVIRUS=1 cargo llvm-cov --locked --no-fail-fast --json --summary-only --output-path "$coverage"

step "Coverage floors"
python3 scripts/check-coverage.py "$coverage"

step "Doc examples (compile_fail proofs; coverage runs none)"
cargo test --locked --doc

step "TypeScript type check"
npm run --silent typecheck

step "Front-end unit tests"
npm test --silent

step "Front-end lint (warnings are errors)"
npm run --silent lint

step "Filipino: how much of the interface has it"
node scripts/filipino.mjs

step "Production build of the front end"
npx vite build --logLevel warn

if [[ "${1:-}" != "--fast" ]]; then
  step "Rust dependencies: licences, bans, sources and advisories"
  cargo deny --locked check

  step "Rust security advisories"
  cargo audit --deny warnings

  step "npm security advisories (high and critical)"
  npm audit --audit-level=high

  step "npm registry signatures and provenance"
  npm audit signatures

  step "Semgrep (registry rules and .semgrep/recordant.yml)"
  semgrep scan --metrics=off --error --quiet \
    --config p/rust --config p/typescript --config p/react \
    --config p/github-actions --config p/secrets --config p/sql-injection \
    --config .semgrep/recordant.yml \
    --exclude node_modules --exclude target --exclude public/build \
    .
fi

printf '\nAll checks passed.\n'
