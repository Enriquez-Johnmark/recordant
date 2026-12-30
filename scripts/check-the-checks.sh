#!/usr/bin/env bash
# Proves that each check can fail (ROADMAP Q1: "a failing check turns CI red,
# shown on purpose for each"). A check that cannot fail gives false comfort.
#
# In a throw-away copy of the committed code (main is never touched), each
# check first runs on the clean copy and must pass; then one deliberate break
# is planted and the same check must FAIL, with output naming that break. A
# failure for some other reason does not count.
#
# Needs what scripts/check.sh needs. Takes a while: it builds the copy.
# Usage: scripts/check-the-checks.sh
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$(mktemp -d)"
COPY="$WORK/repo"
LOG="$WORK/log"
# Share the build cache with the real app so the copy builds faster.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target/check-the-checks}"
export REQUIRE_STORAGE=1

cleanup() { git -C "$ROOT" worktree remove --force "$COPY" >/dev/null 2>&1; rm -rf "$WORK"; }
trap cleanup EXIT

git -C "$ROOT" worktree add --detach --quiet "$COPY" HEAD
cp "$ROOT/.env" "$COPY/.env"
ln -s "$ROOT/node_modules" "$COPY/node_modules"
cd "$COPY"

missed=()
reset() { git -C "$COPY" checkout --quiet -- . && git -C "$COPY" clean -fdq -e .env -e node_modules; }

# check NAME EXPECTED-TEXT SEED-FUNCTION COMMAND...
#   Runs COMMAND on the clean copy (must pass), plants the break, runs it
#   again (must fail, and the output must contain EXPECTED-TEXT).
check() {
  local name="$1" expected="$2" seed="$3"; shift 3
  printf '\n==> %s\n' "$name"
  reset
  if ! "$@" >"$LOG" 2>&1; then
    echo "   the clean copy already fails; cannot judge this check:"; tail -60 "$LOG"
    missed+=("$name (fails on clean code)"); return
  fi
  "$seed"
  if "$@" >"$LOG" 2>&1; then
    echo "   MISSED: the check passed with the break planted"
    missed+=("$name (passed with the break)")
  elif grep -qF -- "$expected" "$LOG"; then
    echo "   caught: failed, naming \"$expected\""
  else
    echo "   failed, but not for the planted reason (expected \"$expected\"):"; tail -20 "$LOG"
    missed+=("$name (failed for another reason)")
  fi
  reset
}

append() { printf '%s\n' "$2" >>"$1"; }

seed_ignored()   { append tests/home.rs $'#[test]\n#[ignore]\nfn planted() {}'; }
seed_format()    { append src/tenancy.rs 'pub fn planted_badly_formatted( ) ->i64{1}'; }
seed_lint()      { append src/tenancy.rs $'pub fn planted_lint(x: i64) -> bool {\n    x == x\n}'; }
seed_test()      { sed -i 's/\.assert_ok()/.assert_not_found()/' tests/home.rs; }
seed_schema()    { cat >database/migrations/2099_01_01_000000_planted.rs <<'EOF'
use laravel::db::Transaction;
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE uploads NO FORCE ROW LEVEL SECURITY").unprepared().await?;
    Ok(())
}
EOF
}
# A function that a later migration replaces as its owner is no use here: the
# migrations then stop before the check. This one is never replaced.
seed_managed()   { sed -i 's/^ALTER FUNCTION console_admin_invitations() OWNER TO recordant_console;/-- planted: no hand-over/' database/sql/0012_invitations.sql; }
seed_types()     { append resources/js/lib/format.ts 'export const planted: number = "not a number";'; }
seed_frontlint() { append resources/js/lib/format.ts 'export const plantedEval = () => eval("1");'; }
seed_coverage()  { sed -i 's/^TOTAL_FLOOR = .*/TOTAL_FLOOR = 100.0/' scripts/check-coverage.py; }
seed_licence()   {
  mkdir -p planted-agpl/src
  printf '[package]\nname = "planted-agpl"\nversion = "0.1.0"\nedition = "2021"\nlicense = "AGPL-3.0-only"\n' >planted-agpl/Cargo.toml
  : >planted-agpl/src/lib.rs
  sed -i 's/^\[dependencies\]/[dependencies]\nplanted-agpl = { path = "planted-agpl" }/' Cargo.toml
  cargo metadata --format-version 1 >/dev/null 2>&1 # refresh Cargo.lock for the copy
}
seed_sql()       { append src/tenancy.rs $'pub fn planted_sql(name: &str) -> laravel::db::AssertSqlSafe<String> {\n    laravel::db::AssertSqlSafe(format!("SELECT 1 FROM users WHERE name = \'{name}\'"))\n}'; }
seed_semgrep()   { append src/tenancy.rs $'pub fn planted_clock() -> std::time::SystemTime {\n    std::time::SystemTime::now()\n}'; }
seed_skills()    { rm .claude/skills/inertia-frontend; }
seed_unit()      { sed -i "/timeZone: 'Asia\/Manila',/d" resources/js/lib/format.ts; }
seed_filipino()  { sed -i 's/"Mag-upload ng file"/"Mag-upload ng {0} file"/' resources/filipino/words.json; }
seed_isolation() { sed -i 's/SET LOCAL ROLE recordant_app/RESET ROLE/' src/tenancy.rs; }
seed_sweep()     { sed -i 's|        route.post("/logout", auth::logout);|&\n        route.get("/inbox/{document}", inbox::show);|' src/routes/web.rs; }
seed_worker()    { append src/jobs/remove_files.rs $'pub async fn planted_job(company: laravel::str::Ulid) -> laravel::Result<()> {\n    crate::tenancy::within(company, async |_| Ok(())).await\n}'; }
seed_program()   { append src/jobs/remove_files.rs $'pub fn planted_program() {\n    let _ = std::process::Command::new("soffice").status();\n}'; }
seed_words()     { append src/http/handlers/home.rs 'pub const PLANTED_WORDS: &str = "SELECT body FROM page_texts WHERE version_id = $1";'; }
seed_users()     { append src/http/handlers/home.rs $'pub async fn planted_users() -> laravel::Result<()> {\n    laravel::db::query!("SELECT email FROM users").select().await?;\n    Ok(())\n}'; }
seed_staff()     { append src/http/handlers/home.rs 'pub const PLANTED_STAFF: &str = "UPDATE users SET is_staff = true WHERE id = $1";'; }
seed_ability()   { append src/http/handlers/home.rs $'pub async fn planted_company(session: laravel::prelude::Session) -> laravel::Result<()> {\n    crate::tenancy::current_company(&session, 1).await?;\n    Ok(())\n}'; }
seed_apiway()    { append src/http/handlers/api/mod.rs $'pub async fn planted_api_company(session: laravel::prelude::Session) -> laravel::Result<()> {\n    crate::abilities::require(&session, 1, crate::abilities::Ability::Use).await?;\n    Ok(())\n}'; }
seed_timefmt()   { append resources/js/pages/Inbox.tsx 'export const plantedClock = (d: Date) => d.toLocaleString();'; }
seed_doctest()   { sed -i 's/^    _private: (),$/    pub _private: (),/' src/reentry.rs; }
seed_testhelp()  { append src/http/handlers/console.rs $'pub fn planted_proof() -> crate::reentry::Reentered {\n    crate::testing::reentered()\n}'; }
seed_members()   { append src/roles.rs $'pub async fn planted_people(tx: &mut Transaction<\'_>) -> laravel::Result<Option<i64>> {\n    db::query!(tx, "SELECT count(*) FROM memberships").scalar().await\n}'; }
seed_logwrite()  { append src/http/handlers/home.rs $'pub async fn planted_entry(tx: &mut laravel::db::Transaction<\'_>) -> laravel::Result<()> {\n    laravel::db::query!(tx, "INSERT INTO activity_log (company_id, id, action) VALUES (\'x\', \'y\', \'z\')").insert().await?;\n    Ok(())\n}'; }
seed_securitylog() { append src/http/handlers/home.rs $'pub async fn planted_security_row() -> laravel::Result<()> {\n    laravel::db::query!("INSERT INTO security_log (id, event) VALUES (\'x\', \'y\')").statement().await?;\n    Ok(())\n}'; }
seed_rowintx()   { append src/http/handlers/home.rs $'pub async fn planted_row_in_a_transaction(company: laravel::str::Ulid) -> laravel::Result<()> {\n    crate::tenancy::within(company, async |_tx| {\n        crate::security::record_or_report(crate::security::Event::StaffCreated { staff: 1 }).await;\n        Ok(())\n    })\n    .await\n}'; }
seed_seclines()  { append src/http/handlers/home.rs $'pub fn planted_security_line() {\n    tracing::info!(target: "recordant::security", "signed in");\n}'; }
seed_version()   { append src/http/handlers/home.rs $'pub async fn planted_version(tx: &mut laravel::db::Transaction<\'_>) -> laravel::Result<()> {\n    laravel::db::query!(tx, "INSERT INTO versions (company_id, id, document_id) VALUES (\'x\', \'y\', \'z\')").insert().await?;\n    Ok(())\n}'; }
seed_states()    { append src/http/handlers/home.rs $'pub async fn planted_state(tx: &mut laravel::db::Transaction<\'_>) -> laravel::Result<()> {\n    laravel::db::query!(tx, "UPDATE version_states SET state = \'official\'").update().await?;\n    Ok(())\n}'; }
seed_docread()   { append src/http/handlers/home.rs $'pub async fn planted_document_read(tx: &mut laravel::db::Transaction<\'_>) -> laravel::Result<()> {\n    laravel::db::query!(tx, "SELECT title FROM documents").select().await?;\n    Ok(())\n}'; }
seed_purge()     { append src/http/handlers/home.rs $'pub async fn planted_purge(tx: &mut laravel::db::Transaction<\'_>) -> laravel::Result<()> {\n    laravel::db::query!(tx, "SELECT storage_key FROM purge_trashed_document(\'x\', false)").select().await?;\n    Ok(())\n}'; }
seed_guard()     { append src/http/handlers/home.rs $'pub async fn planted_unguarded() -> laravel::Result<()> {\n    laravel::db::query!("SELECT title FROM documents").select().await?;\n    Ok(())\n}'; }

seed_criteria()  { sed -i 's/`a_document_has_at_most_one_official_version`/`a_test_that_was_renamed`/' docs/planning/ROADMAP.md; }
seed_threats()   { sed -i 's/`a_reset_link_works_once`/`a_threat_test_that_was_renamed`/' docs/planning/THREAT-MODEL.md; }
seed_migration() { printf 'ALTER TABLE documents ADD COLUMN planted timestamptz NOT NULL DEFAULT clock_timestamp();\n' > database/sql/9999_planted.sql; }

# An old package, as Python installs one, in an image a server would run.
seed_image()     {
  mkdir -p containers/meaning/pillow-9.0.0.dist-info
  printf 'Metadata-Version: 2.1\nName: pillow\nVersion: 9.0.0\n' >containers/meaning/pillow-9.0.0.dist-info/METADATA
  append containers/meaning/Dockerfile 'COPY pillow-9.0.0.dist-info /meaning/python/lib/python3.13/site-packages/pillow-9.0.0.dist-info/'
}

# The break is in the floor alone, so the second time reads what the tests
# covered the first time: they take over a quarter of an hour.
coverage_run() {
  if [[ -s "$WORK/coverage.json" ]]; then python3 scripts/check-coverage.py "$WORK/coverage.json"; return; fi
  # A build of its own, as large as the one before it: a GitHub runner has no
  # room for both, and nothing after this needs the first.
  if [[ "$CARGO_TARGET_DIR" == "$ROOT/target/check-the-checks" ]]; then rm -rf "$CARGO_TARGET_DIR/debug"; fi
  # The tests' own output is long: only what failed is worth reading.
  if ! cargo llvm-cov --locked --json --summary-only --output-path "$WORK/coverage.json" >"$WORK/tests" 2>&1; then
    grep -E '^test .*FAILED|panicked at|^error' -A2 "$WORK/tests" | head -60
    return 1
  fi
  python3 scripts/check-coverage.py "$WORK/coverage.json"
}
semgrep_run() { semgrep scan --metrics=off --error --quiet --config .semgrep/recordant.yml --exclude node_modules --exclude target --exclude public/build .; }

# First, while there is room: what is known of weaknesses takes 4 GB, which
# goes again before anything is built.
export IMAGE_SCAN_CACHE="${IMAGE_SCAN_CACHE:-$WORK/known}"
check "Container images"           "meaning: pillow 9.0.0 has"              seed_image     python3 scripts/check-images.py meaning
rm -rf "$WORK/known"
check "Ignored-test check"         "without a reason"                       seed_ignored   scripts/check-ignored-tests.sh
check "Rust formatting"            "planted_badly_formatted"                seed_format    cargo fmt --all --check
check "Rust lints"                 "eq_op"                                  seed_lint      cargo clippy --all-targets --locked -- -D warnings
check "Rust tests"                 "the_welcome_page_renders ... FAILED"               seed_test      cargo test --locked --test home
check "Isolation sweep: company filter" "to someone working in company A"      seed_isolation cargo test --locked --test isolation company_a_never_reaches_company_b
check "Isolation sweep: every route" "routes not in the isolation sweep"      seed_sweep     cargo test --locked --test isolation every_route_is_in_the_sweep
check "Schema tests"               "company tables without full row-level security" seed_schema cargo test --locked --test schema
check "Managed PostgreSQL check"   "not all owned by recordant_console"     seed_managed   scripts/check-managed-postgres.sh
check "Acceptance criteria"        "names what is not there: a_test_that_was_renamed" seed_criteria python3 scripts/check-criteria.py
check "Threat model"               "names what is not there: a_threat_test_that_was_renamed" seed_threats python3 scripts/check-criteria.py
check "Migration linter"           "adding-field-with-default"              seed_migration scripts/check-migrations.sh
check "TypeScript type check"      "TS2322"                                 seed_types     npm run --silent typecheck
check "Front-end lint"             "no-eval"                                seed_frontlint npm run --silent lint
check "Filipino texts"              "not the same places for values"        seed_filipino  node scripts/filipino.mjs
check "Front-end unit tests"       "a UTC evening is the next morning in Manila" seed_unit npm test --silent
check "Doc examples"               "compile fail ... FAILED"                seed_doctest   cargo test --locked --doc
check "Coverage floors"            "below 100.0%"                           seed_coverage  coverage_run
check "Licence check (AGPL)"       "AGPL-3.0-only"                          seed_licence   cargo deny check licenses
check "Semgrep project rules"      "recordant.time-from-the-app-clock"      seed_semgrep   semgrep_run
check "Company guard rule"         "recordant.company-tables-only-through-the-guard" seed_guard semgrep_run
check "Text rule"                  "recordant.text-only-through-its-reader" seed_words semgrep_run
check "File tools rule"            "recordant.programs-only-in-the-tools" seed_program semgrep_run
check "Worker guard rule"          "recordant.jobs-run-as-the-worker" seed_worker semgrep_run
check "Users guard rule"           "recordant.users-outside-the-guard-only-for-sign-in" seed_users semgrep_run
check "Deactivated people rule"    "recordant.memberships-say-who-is-deactivated" seed_members semgrep_run
check "Log writer rule"           "recordant.activity-log-only-through-its-writer" seed_logwrite semgrep_run
check "Version writer rule"        "recordant.versions-only-through-their-writer" seed_version semgrep_run
check "Version state rule"         "recordant.version-states-only-through-their-writer" seed_states semgrep_run
check "Folder access rule"         "recordant.documents-only-through-folder-access" seed_docread semgrep_run
check "Permanent delete rule"      "recordant.permanent-delete-only-through-trash" seed_purge semgrep_run
check "Security log writer rule" "recordant.security-log-only-through-its-writer" seed_securitylog semgrep_run
check "Security log rollback rule" "recordant.security-log-not-inside-a-transaction" seed_rowintx semgrep_run
check "Security app-log rule"     "recordant.security-events-not-in-the-app-log" seed_seclines semgrep_run
check "Staff flag rule"           "recordant.staff-flag-only-from-the-staff-command" seed_staff semgrep_run
check "Ability check rule"         "recordant.company-only-through-abilities" seed_ability semgrep_run
check "API company rule"           "recordant.api-company-only-through-its-connection" seed_apiway semgrep_run
check "Fixed SQL rule"             "recordant.no-sql-built-at-runtime"      seed_sql       semgrep_run
check "Test helpers rule"          "recordant.test-helpers-stay-in-tests"   seed_testhelp  semgrep_run
check "Manila time rule"           "recordant.times-shown-through-format"   seed_timefmt   semgrep_run
check "Agent skills check"         "Claude Code would not see the skill"    seed_skills    python3 scripts/check-agent-skills.py

printf '\n'
if ((${#missed[@]})); then
  printf 'Checks that did not prove they can fail:\n' >&2
  printf '  - %s\n' "${missed[@]}" >&2
  exit 1
fi
echo "Every check failed on its planted break, and passed without it."
