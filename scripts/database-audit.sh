#!/usr/bin/env bash
# What is done in the database by hand is written down (ROADMAP W11.7,
# D-223): on a PostgreSQL server of its own, thrown away at the end, with the
# settings AWS's gets (infrastructure/site/database.json) and the roles of
# database/provision.sql, someone with each login works by hand, and the
# server's log is asked what it says.
#
# Needs PostgreSQL 16's programs and python3. Touches no other database.
#
# Usage: scripts/database-audit.sh
#        AUDIT_PORT=5497 ...  another port
#        PG_BIN=/path ...     where PostgreSQL's programs are
set -euo pipefail
cd "$(dirname "$0")/.."

bin="${PG_BIN:-/usr/lib/postgresql/16/bin}"
port="${AUDIT_PORT:-5497}"
[[ -x "$bin/initdb" ]] || { echo "database-audit: no PostgreSQL programs in $bin (set PG_BIN)" >&2; exit 1; }

# PostgreSQL refuses to run as root.
as_server() { if [[ $EUID -eq 0 ]]; then runuser -u postgres -- "$@"; else "$@"; fi; }
server="$(mktemp -d)"
if [[ $EUID -eq 0 ]]; then chown postgres "$server"; fi
end() {
  as_server "$bin/pg_ctl" -D "$server/data" -m immediate stop > /dev/null 2>&1 || true
  rm -rf "$server"
}
trap end EXIT

as_server "$bin/initdb" -D "$server/data" -U administrator --auth=trust -E UTF8 --locale=C.UTF-8 > /dev/null
{
  echo "port = $port"
  echo "listen_addresses = '127.0.0.1'"
  echo "unix_socket_directories = '$server'"
  echo "fsync = off"
  # As AWS begins each line: when, from where, who, in which database.
  echo "log_line_prefix = '%t:%r:%u@%d:[%p]:'"
  # The settings themselves; those of AWS alone mean nothing here.
  python3 - infrastructure/site/database.json <<'PY'
import json
import sys

for name, value in json.load(open(sys.argv[1])).items():
    if not name.startswith("rds."):
        print(f"{name} = '{value}'")
PY
} | as_server tee -a "$server/data/postgresql.conf" > /dev/null
as_server "$bin/pg_ctl" -D "$server/data" -w -l "$server/log" start > /dev/null

by() { "$bin/psql" -X -q -v ON_ERROR_STOP=1 "postgres://$1@127.0.0.1:$port/$2" "${@:3}"; }
for _ in 1 2; do
  PGOPTIONS="-c client_min_messages=warning" by administrator postgres -v owner=recordant_owner -v database=recordant -f database/provision.sql
done
by recordant_owner recordant -c 'CREATE TABLE things (id int, name text); GRANT SELECT, INSERT, UPDATE ON things TO recordant_app, recordant_worker'

# What the app and the worker do all day.
refused=yes
for login in recordant_app recordant_worker; do
  by "$login" recordant -c "INSERT INTO things VALUES (1, 'what $login does'); SELECT * FROM things; UPDATE things SET id = 2" > /dev/null
  # What neither ever does, but whoever has its password might.
  by "$login" recordant -c "ALTER ROLE $login SET search_path = elsewhere"
  by "$login" recordant -c "SET log_statement = 'none'" 2> /dev/null && refused=no
done

# What an administrator does by hand.
by administrator recordant > /dev/null <<'SQL'
SELECT 'looked at', name FROM things;
UPDATE things SET name = 'changed by hand';
ALTER ROLE recordant_app CREATEDB;
ALTER ROLE recordant_app NOCREATEDB;
ALTER TABLE things DISABLE ROW LEVEL SECURITY;
CREATE ROLE somebody LOGIN;
SELECT count(*) FROM things WHERE name = $1 \bind 'a value beside it' \g
SET log_statement = 'none';
UPDATE things SET name = 'after it was turned off';
SQL
# A login nobody thought of when the settings were made.
by somebody postgres -c "SELECT 'by somebody'" > /dev/null

log="$(cat "$server/log")"
faults=0
says() { if grep -qE -- "$2" <<<"$log"; then echo "ok: $1"; else echo "FAILED: $1"; faults=1; fi; }
never() { if grep -qE -- "$2" <<<"$log"; then echo "FAILED: $1"; faults=1; else echo "ok: $1"; fi; }
hand='administrator@recordant:.*(statement|execute <unnamed>): .*'
says "a change of a row by hand" "${hand}changed by hand"
says "a look at rows by hand" "${hand}looked at"
says "a change of a login" "${hand}ALTER ROLE recordant_app CREATEDB"
says "a change of a table" "${hand}ALTER TABLE things DISABLE ROW LEVEL SECURITY"
says "that a statement had a value beside it" "${hand}WHERE name = \\\$1"
never "the value itself" 'a value beside it'
says "that writing down was turned off" "${hand}SET log_statement = 'none'"
says "who signed in, and to what" 'connection authorized: user=administrator database=recordant'
says "a sign-out" 'administrator@recordant:.*disconnection'
says "a migration" 'recordant_owner@recordant:.*statement: CREATE TABLE things'
says "what a login does that nobody thought of" 'somebody@postgres:.*statement: .*by somebody'
for login in recordant_app recordant_worker; do
  says "a change made with the login of $login" "$login@recordant:.*statement: ALTER ROLE $login SET"
  never "nothing of what $login does all day" "what $login does|$login@recordant:.*(SELECT|INSERT|UPDATE) "
done
if [[ $refused == yes ]]; then echo "ok: neither can turn it off"; else echo "FAILED: neither can turn it off"; faults=1; fi
[[ $faults -eq 0 ]] || { echo "database-audit: not all of it is written down as it should be" >&2; exit 1; }
echo "ok: what is done in the database by hand is written down"
