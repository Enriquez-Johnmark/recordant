#!/usr/bin/env bash
# The database with 100,000 Documents (ROADMAP Q5, D-174). On a PostgreSQL
# server of its own, thrown away at the end, it
#   1. applies the migrations to an older large database, when given one;
#   2. fills a new one with made-up companies (scripts/large/data.sql);
#   3. opens every main page of the app as its own database login, and fails
#      if a query reads through a large table or a page takes over a second
#      (scripts/large/pages.cjs);
#   4. saves it, restores it under another name, and compares the two;
#   5. has three admins change the same things of the restored one at the same
#      moment (scripts/large/at-once.cjs, D-176);
#   6. compares how long Search takes for a word in closed Documents and for
#      one that is nowhere (scripts/large/hints.cjs, D-206).
#
# Needs PostgreSQL 16's programs, a built app and front end, npm ci, .env and
# scripts/storage-server.py running: the check of the Activity log asks it for
# the log's digests (W5.2).
# Touches no other database.
#
# Usage: scripts/large-database.sh
#        DOCUMENTS=5000 ...       a smaller one, to try a change
#        LARGE_DIR=/tmp/x ...     where the plans, the report and the dump go
#        OLDER=/tmp/old.dump ...  a dump this script made before
#        KEEP=1 ...               leave the server running, and say where
set -euo pipefail
cd "$(dirname "$0")/.."

documents="${DOCUMENTS:-100000}"
out="$(realpath -m "${LARGE_DIR:-$(mktemp -d)}")"
app="$PWD/target/debug/recordant"
bin="${PG_BIN:-/usr/lib/postgresql/16/bin}"
port="${LARGE_PORT:-5499}"
password="correct horse battery"
stop() { echo "large-database: $1" >&2; exit 1; }
[[ -x "$bin/initdb" ]] || stop "no PostgreSQL programs in $bin (set PG_BIN)"
[[ -x "$app" ]] || stop "build the app first: cargo build --locked"
[[ -f public/build/manifest.json ]] || stop "build the front end first: npx vite build"
(exec 3<>/dev/tcp/127.0.0.1/9000) 2>/dev/null || stop "no S3-compatible server on 127.0.0.1:9000"
mkdir -p "$out"

# PostgreSQL refuses to run as root.
as_server() { if [[ $EUID -eq 0 ]]; then runuser -u postgres -- "$@"; else "$@"; fi; }
server="$(mktemp -d)"
if [[ $EUID -eq 0 ]]; then chown postgres "$server"; fi
# What PostgreSQL did goes to a log in memory: over a gigabyte of plans is
# written while the pages are timed, and a page would wait for a slow disk.
logs="$(mktemp -d -p "$([[ -w /dev/shm ]] && echo /dev/shm || echo "$server")")"
if [[ $EUID -eq 0 ]]; then chown postgres "$logs"; fi
web=""
meaning=""
end() {
  if [[ -n "$meaning" ]]; then kill "$meaning" 2>/dev/null || true; fi
  if [[ -n "$web" ]]; then kill "$web" 2>/dev/null || true; fi
  if [[ -n "${KEEP:-}" ]]; then echo "still running: postgres://admin@127.0.0.1:$port/large, in $server and $logs"; return; fi
  as_server "$bin/pg_ctl" -D "$server/data" -m immediate stop > /dev/null 2>&1 || true
  rm -rf "$server" "$logs"
}
trap end EXIT

as_server "$bin/initdb" -D "$server/data" -U admin --auth=trust -E UTF8 --locale=C.UTF-8 > "$out/server.log"
# Nothing here has to survive a power cut. The plan of every query, with what
# it really read, goes to a log a program can read.
cat <<CONF | as_server tee -a "$server/data/postgresql.conf" > /dev/null
port = $port
listen_addresses = '127.0.0.1'
unix_socket_directories = '$server'
fsync = off
full_page_writes = off
shared_buffers = 512MB
maintenance_work_mem = 256MB
max_wal_size = 4GB
logging_collector = on
log_directory = '$logs'
log_filename = 'plans'
log_destination = 'jsonlog'
log_file_mode = 0644
# So that a page opened slowly shows whether a statement took the time. As
# on a real server, without the values in it (W4.7).
log_min_duration_statement = 250
log_parameter_max_length = 0
CONF
as_server "$bin/pg_ctl" -D "$server/data" -w -l "$server/start.log" start > /dev/null
admin="postgres://admin@127.0.0.1:$port"
ask() { "$bin/psql" -X -q -At -v ON_ERROR_STOP=1 "$admin/$1" "${@:2}"; }
as_owner() { DATABASE_URL="postgres://recordant_owner@127.0.0.1:$port/$1" "$app" "${@:2}"; }
as_app() { DATABASE_URL="postgres://recordant_app@127.0.0.1:$port/$1" "$app" "${@:2}"; }
provision() { "$bin/psql" -X -q "$admin/postgres" -v owner=recordant_owner -v database="$1" -f database/provision.sql >> "$out/provision.log" 2>&1; }
took() { echo "$1 (${SECONDS}s)"; SECONDS=0; }
SECONDS=0

if [[ -n "${OLDER:-}" ]]; then
  provision older
  "$bin/pg_restore" --exit-on-error -j 4 -d "$admin/older" "$OLDER"
  took "ok: an older large database is back"
  before=$(ask older -c "SELECT count(*) FROM migrations")
  as_owner older migrate > "$out/migrate-older.log" 2>&1 || { tail -20 "$out/migrate-older.log" >&2; stop "a migration fails on a database with Documents in it"; }
  took "ok: $(($(ask older -c "SELECT count(*) FROM migrations") - before)) new migrations ran on it"
  ask postgres -c "DROP DATABASE older"
fi

provision large
as_owner large migrate > "$out/migrate.log" 2>&1
hash="$(node -e "console.log(require('bcryptjs').hashSync(process.argv[1], 10))" "$password")"
"$bin/psql" -X -q "$admin/large" -v documents="$documents" -v password_hash="$hash" -f scripts/large/data.sql > /dev/null
ask large -c "VACUUM ANALYZE"
# What was filled goes to the disk now, not while the pages are timed.
ask large -c "CHECKPOINT"
sync
took "ok: $documents Documents are in, with their Versions, files, uploads and log"

# What every Fact means, in numbers of the right size that say nothing (W14.18).
export MEANING_SOCKET="$out/meaning.sock"
python3 scripts/meaning-stand-in.py "$MEANING_SOCKET" > "$out/meaning.log" 2>&1 & meaning=$!
for _ in $(seq 40); do [[ -S "$MEANING_SOCKET" ]] && break; sleep 0.25; done
as_app large facts:read > "$out/facts.log" 2>&1 || { tail -5 "$out/facts.log" >&2; stop "the Facts were not read"; }
[[ "$(ask large -c "SELECT count(*) FROM fact_meanings WHERE numbers IS NULL")" == 0 ]] || stop "some Facts were not read"
ask large -c "VACUUM ANALYZE fact_meanings"
took "ok: $(ask large -c "SELECT count(*) FROM fact_meanings") Facts are read for Search"

# Before the plans are written: a real server never does that (W4.7).
as_app large db:check-login > /dev/null || stop "the app is not using its own login, or the database's log keeps what people type"
# From here on, the plan of every query the app runs, inside functions too.
ask postgres -c "ALTER DATABASE large SET session_preload_libraries = 'auto_explain'" \
  -c "ALTER DATABASE large SET auto_explain.log_min_duration = 0" \
  -c "ALTER DATABASE large SET auto_explain.log_analyze = on" \
  -c "ALTER DATABASE large SET auto_explain.log_timing = off" \
  -c "ALTER DATABASE large SET auto_explain.log_format = 'json'" \
  -c "ALTER DATABASE large SET auto_explain.log_nested_statements = on"
export LARGE_WEB_PORT="${LARGE_WEB_PORT:-8099}"
# Two connections, so a statement soon runs often enough for PostgreSQL to
# try the one plan it keeps for any values, as it does on a busy server.
DATABASE_URL="postgres://recordant_app@127.0.0.1:$port/large" DB_MAX_CONNECTIONS=2 APP_URL="http://127.0.0.1:$LARGE_WEB_PORT" AI=true \
  "$app" serve --port "$LARGE_WEB_PORT" > "$out/web.log" 2>&1 & web=$!
until_it_answers() { for _ in $(seq 120); do curl -sfo /dev/null "http://127.0.0.1:$LARGE_WEB_PORT/login" && break; sleep 0.25; done; }
until_it_answers
export LARGE_PSQL="$bin/psql"
quick=yes
LARGE_ADMIN="$admin/large" LARGE_LOG="$logs/plans.json" node scripts/large/pages.cjs "$out" || quick=no
grep -aE '"message":"(checkpoint|duration: [0-9.]+ ms  (statement|parse|bind|execute))' "$logs/plans.json" |
  node -e 'for (const line of require("fs").readFileSync(0, "utf8").trim().split("\n")) if (line) { const { timestamp, message } = JSON.parse(line); console.log(timestamp, message.replace(/\s+/g, " ").slice(0, 300)); }' > "$out/slow.txt" || true
[[ $quick == yes ]] || { tail -15 "$out/web.log" >&2; cat "$out/slow.txt" >&2; stop "the pages are not all quick enough"; }
kill "$web"; wait "$web" 2>/dev/null || true; web=""
took "ok: every main page finds its rows through an index, in time"
ask postgres -c "ALTER DATABASE large RESET ALL"

# A backup is worth what comes back from it.
"$bin/pg_dump" -Fc -Z 6 -d "$admin/large" -f "$out/large.dump"
provision restored
"$bin/pg_restore" --exit-on-error -j 4 -d "$admin/restored" "$out/large.dump"
# A restored database knows nothing of its tables' sizes, and is slow without.
ask restored -c "ANALYZE"
took "ok: saved and restored ($(du -h "$out/large.dump" | cut -f1))"
for database in large restored; do
  # The rules, but for the lines that name the moment or the server, and for
  # brackets: PostgreSQL drops the ones a rule can do without once it is read
  # back.
  "$bin/pg_dump" --schema-only -d "$admin/$database" | grep -vE '^(--|\\(un)?restrict)' | tr -d '()' > "$out/$database.sql"
  ask "$database" -f scripts/large/count.sql > "$out/$database.counts"
done
diff "$out/large.sql" "$out/restored.sql" > "$out/rules.diff" || { head -40 "$out/rules.diff" >&2; stop "the restored database has other rules"; }
diff "$out/large.counts" "$out/restored.counts" >&2 || stop "the restored database holds something else"
as_app restored db:check-login > /dev/null
took "ok: the same rules, rows and Activity log entries came back"

# As our web server looks at the copy AWS restores each month (W7.5): from the
# real database, where it writes down what it found.
ask large -c "INSERT INTO server_reports VALUES ('web', 10, 0, now())"
ask restored -c "INSERT INTO server_reports VALUES ('web', 10, 0, now())"
DIGESTS_ACCESS_KEY_ID=dev-web-digests DIGESTS_SECRET_ACCESS_KEY=dev-web-digests \
  as_app large restore:check "127.0.0.1:$port/restored" --job=large > "$out/restore-check.log" 2>&1 || { tail -5 "$out/restore-check.log" >&2; stop "a copy that came back whole does not pass its check"; }
[[ "$(ask large -c "SELECT whole FROM restore_checks WHERE job = 'large'")" == t ]] || stop "what the check found is not written down"
ask restored -c "ALTER TABLE documents NO FORCE ROW LEVEL SECURITY"
! DIGESTS_ACCESS_KEY_ID=dev-web-digests DIGESTS_SECRET_ACCESS_KEY=dev-web-digests \
  as_app large restore:check "127.0.0.1:$port/restored" >> "$out/restore-check.log" 2>&1 || stop "a copy that keeps companies apart no more passes its check"
ask restored -c "ALTER TABLE documents FORCE ROW LEVEL SECURITY"
took "ok: $(grep -m1 -oE '[0-9]+ compan.*' "$out/restore-check.log" | sed 's/ as they were\.$//') were found whole in the copy"

# As many connections as people sending at once, so that they really meet.
DATABASE_URL="postgres://recordant_app@127.0.0.1:$port/restored" DB_MAX_CONNECTIONS=16 APP_URL="http://127.0.0.1:$LARGE_WEB_PORT" \
  "$app" serve --port "$LARGE_WEB_PORT" > "$out/web-at-once.log" 2>&1 & web=$!
until_it_answers
LARGE_ADMIN="$admin/restored" node scripts/large/at-once.cjs || stop "people doing things at the same moment get errors, or break a rule"
took "ok: nothing breaks when three admins change the same things at once"

LARGE_ADMIN="$admin/restored" node scripts/large/hints.cjs || stop "how fast Search answers says what is in closed Documents"
kill "$web"; wait "$web" 2>/dev/null || true; web=""
took "ok: Search answers as fast for a word in closed Documents as for one that is nowhere"

as_app restored activity:verify > "$out/verify.log" || { tail -5 "$out/verify.log" >&2; stop "the restored Activity log's chain is broken"; }
took "ok: the restored Activity log's chain holds, with what they did"
echo "the plans and the report are in $out"
