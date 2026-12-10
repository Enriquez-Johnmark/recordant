#!/usr/bin/env bash
# Runs every migration as an ORDINARY database user, the way managed
# PostgreSQL works (the user that runs migrations is never a superuser), then
# checks that company isolation and the sign-in lookup still hold.
#
# Why: the tests connect as a superuser, and a superuser skips row-level
# security. A bug that appears only under an ordinary owner (as in
# migration 2026_12_10_000000) passes every test. This check catches it.
#
# Needs: psql, and DATABASE_URL (from the shell or .env) for a superuser on
# the test server. It creates and then removes one role and one database.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ -z "${DATABASE_URL:-}" ]]; then
  DATABASE_URL=$(sed -n 's/^DATABASE_URL=//p' .env)
fi
ADMIN_URL=$DATABASE_URL
SERVER=$(sed -E 's#^postgres(ql)?://[^@]*@([^/]+)/.*$#\2#' <<<"$ADMIN_URL")
OWNER=recordant_managed_owner
DB=recordant_managed_check
OWNER_URL="postgres://$OWNER:$OWNER@$SERVER/$DB"

admin() { psql -X -q -v ON_ERROR_STOP=1 "$ADMIN_URL" "$@"; }
# The administrator, connected to the check database.
admin_check_db() { psql -X -q -v ON_ERROR_STOP=1 "${ADMIN_URL%/*}/$DB" "$@"; }

cleanup() {
  admin -c "DROP DATABASE IF EXISTS $DB WITH (FORCE)" -c "DROP ROLE IF EXISTS $OWNER" >/dev/null 2>&1 || true
}
trap cleanup EXIT

if [[ $(admin -At -c "SELECT rolsuper FROM pg_roles WHERE rolname = current_user") != t ]]; then
  echo "DATABASE_URL must name a superuser on the test server (it creates a role and a database)." >&2
  exit 1
fi

cleanup
admin -c "CREATE ROLE $OWNER LOGIN CREATEDB CREATEROLE NOSUPERUSER NOBYPASSRLS PASSWORD '$OWNER'" \
      -c "CREATE DATABASE $DB OWNER $OWNER"

# On a fresh server (CI runs this before the tests) the owner creates the
# roles itself. Where they already exist, made by another user, the migration
# must refuse with instructions; then an administrator grants the role once,
# as provisioning would, and the migration must succeed.
if [[ $(admin -At -c "SELECT count(*) FROM pg_roles WHERE rolname = 'recordant_lookup'") == 1 ]]; then
  echo "recordant_lookup already exists: checking the refusal, then the administrator's grant."
  if out=$(DATABASE_URL=$OWNER_URL cargo run --locked --quiet -- migrate 2>&1); then
    echo "The migration should have refused to take on a role created by another user." >&2
    exit 1
  fi
  grep -q "recordant_lookup was created by another user" <<<"$out" || { echo "$out" >&2; exit 1; }
  admin -c "DROP DATABASE $DB WITH (FORCE)" -c "CREATE DATABASE $DB OWNER $OWNER" \
        -c "GRANT recordant_lookup TO $OWNER WITH INHERIT FALSE, SET TRUE"
else
  echo "Fresh server: the owner creates the Recordant roles itself."
fi

echo "Migrating as $OWNER (no SUPERUSER, no BYPASSRLS)..."
DATABASE_URL=$OWNER_URL cargo run --locked --quiet -- migrate

# Test data, written by the administrator. (Forced row-level security stops
# even the owner from creating a company, since no company is set yet: how our
# staff create companies is designed in W1.1.)
admin_check_db <<'SQL'
INSERT INTO companies (id, name, slug) VALUES
    ('01KC0000000000000000000ACM', 'Acme', 'acme'),
    ('01KC0000000000000000000BRV', 'Bravo', 'bravo');
INSERT INTO users (name, email, password, created_at, updated_at)
    VALUES ('Alice', 'alice@acme.test', 'x', now(), now());
INSERT INTO memberships (company_id, user_id, role)
    SELECT c.id, u.id, 'owner' FROM companies c, users u WHERE c.slug = 'acme' AND u.email = 'alice@acme.test';
SQL

# The checks. Each failure raises an error, which fails this script.
admin_check_db <<SQL
DO \$\$
DECLARE
    alice bigint := (SELECT id FROM users WHERE email = 'alice@acme.test');
    acme text := (SELECT id FROM companies WHERE slug = 'acme');
    bravo text := (SELECT id FROM companies WHERE slug = 'bravo');
    found text[];
    seen bigint;
BEGIN
    IF (SELECT r.rolname FROM pg_proc p JOIN pg_roles r ON r.oid = p.proowner
        WHERE p.proname = 'user_company_ids') <> 'recordant_lookup' THEN
        RAISE EXCEPTION 'user_company_ids() is not owned by recordant_lookup';
    END IF;

    -- The owner itself is bound by row-level security (it is forced).
    SET LOCAL ROLE $OWNER;
    PERFORM set_config('app.company_id', '', true);
    SELECT count(*) INTO seen FROM memberships;
    IF seen <> 0 THEN
        RAISE EXCEPTION 'the owner sees % memberships with no company set (expected 0)', seen;
    END IF;
    RESET ROLE;

    -- The web app's role, with another company set, as at sign-in.
    PERFORM set_config('app.company_id', bravo, true);
    SET LOCAL ROLE recordant_app;
    SELECT array_agg(company_id::text) INTO found FROM user_company_ids(alice);
    IF found IS DISTINCT FROM ARRAY[acme] THEN
        RAISE EXCEPTION 'sign-in lookup returned % (expected {%})', found, acme;
    END IF;
    SELECT count(*) INTO seen FROM memberships;
    IF seen <> 0 THEN
        RAISE EXCEPTION 'the app role in Bravo sees % of Acme''s memberships (expected 0)', seen;
    END IF;
    RESET ROLE;

    -- The web app's role with no company set: an error, not an empty answer.
    PERFORM set_config('app.company_id', '', true);
    SET LOCAL ROLE recordant_app;
    BEGIN
        SELECT count(*) INTO seen FROM memberships;
        RAISE EXCEPTION 'the app role read memberships with no company set (expected an error)';
    EXCEPTION WHEN insufficient_privilege THEN
        NULL;
    END;
    RESET ROLE;
END
\$\$;
SQL

echo "Managed PostgreSQL check passed: migrations ran as an ordinary user, isolation and sign-in lookup hold, no company means an error."
