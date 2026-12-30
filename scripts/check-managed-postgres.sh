#!/usr/bin/env bash
# Runs every migration the way production will, on managed PostgreSQL:
# an administrator who is NO SUPERUSER, as on any managed server, provisions
# the roles (database/provision.sql), an ORDINARY
# owner runs the migrations (no SUPERUSER, BYPASSRLS, CREATEROLE or
# CREATEDB), and the app logs in as recordant_app itself, the scan worker as
# recordant_worker (W3.5). Then it checks that company isolation, the sign-in
# lookup and both logins hold.
#
# Why: the tests connect as a superuser, and a superuser skips row-level
# security. A bug that appears only under an ordinary owner (as in
# migration 2026_12_10_000000) passes every test. This check catches it.
#
# Needs: psql, and DATABASE_URL (from the shell or .env) for a superuser on
# the test server. It creates and then removes two roles and one database, and
# gives recordant_app and recordant_worker a login for the run, then puts them
# back as they were.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ -z "${DATABASE_URL:-}" ]]; then
  DATABASE_URL=$(sed -n 's/^DATABASE_URL=//p' .env)
fi
ADMIN_URL=$DATABASE_URL
SERVER=$(sed -E 's#^postgres(ql)?://[^@]*@([^/]+)/.*$#\2#' <<<"$ADMIN_URL")
OWNER=recordant_managed_owner
PROVISIONER=recordant_managed_admin
DB=recordant_managed_check
APP_PASSWORD=recordant_managed_app
WORKER_PASSWORD=recordant_managed_worker
PROVISIONER_URL="postgres://$PROVISIONER:$PROVISIONER@$SERVER/postgres"
OWNER_URL="postgres://$OWNER:$OWNER@$SERVER/$DB"
APP_URL="postgres://recordant_app:$APP_PASSWORD@$SERVER/$DB"
WORKER_URL="postgres://recordant_worker:$WORKER_PASSWORD@$SERVER/$DB"

admin() { psql -X -q -v ON_ERROR_STOP=1 "$ADMIN_URL" "$@"; }
# Who provisions: CREATEROLE and CREATEDB, never SUPERUSER.
provisioner() { psql -X -q -v ON_ERROR_STOP=1 "$PROVISIONER_URL" "$@"; }
# The superuser, connected to the check database.
admin_check_db() { psql -X -q -v ON_ERROR_STOP=1 "${ADMIN_URL%/*}/$DB" "$@"; }
# The app's own login, connected to the check database.
as_app() { psql -X -q -v ON_ERROR_STOP=1 "$APP_URL" "$@"; }
# The scan worker's own login, connected to the check database.
as_worker() { psql -X -q -v ON_ERROR_STOP=1 "$WORKER_URL" "$@"; }

if [[ $(admin -At -c "SELECT rolsuper FROM pg_roles WHERE rolname = current_user") != t ]]; then
  echo "DATABASE_URL must name a superuser on the test server (it creates a role and a database)." >&2
  exit 1
fi

# Both logins are shared by every database on this server: note how each is
# now (login, password hash), so the cleanup can put it back exactly.
login_now() {
  admin -At -c "SELECT CASE WHEN rolcanlogin THEN 'LOGIN' ELSE 'NOLOGIN' END || ' PASSWORD ' || coalesce(quote_literal(rolpassword), 'NULL')
                FROM pg_authid WHERE rolname = '$1'"
}
APP_BEFORE=$(login_now recordant_app)
WORKER_BEFORE=$(login_now recordant_worker)

cleanup() {
  admin -c "DROP DATABASE IF EXISTS $DB WITH (FORCE)" -c "DROP ROLE IF EXISTS $OWNER" -c "DROP ROLE IF EXISTS $PROVISIONER" >/dev/null 2>&1 || true
  if [[ -n "$APP_BEFORE" ]]; then
    admin -c "ALTER ROLE recordant_app $APP_BEFORE" >/dev/null 2>&1 || true
  fi
  if [[ -n "$WORKER_BEFORE" ]]; then
    admin -c "ALTER ROLE recordant_worker $WORKER_BEFORE" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

cleanup
admin -c "CREATE ROLE $PROVISIONER LOGIN CREATEROLE CREATEDB PASSWORD '$PROVISIONER'"
# Roles belong to the whole server, and the tests may have made ours already:
# give the administrator the hold on them that it has on those it creates.
admin <<SQL
SELECT format('GRANT %I TO $PROVISIONER WITH ADMIN TRUE, INHERIT FALSE, SET FALSE', rolname) FROM pg_roles
WHERE rolname IN ('recordant_app', 'recordant_worker', 'recordant_purge', 'recordant_lookup', 'recordant_console', 'recordant_chain', 'recordant_copy', 'recordant_search') \gexec
SQL
provisioner -c "CREATE ROLE $OWNER LOGIN PASSWORD '$OWNER'"
provision() { provisioner -v owner="$OWNER" -v database="$DB" -f database/provision.sql >/dev/null; }

echo "Provisioning as an administrator without SUPERUSER (database/provision.sql)..."
provision
provisioner -c "ALTER ROLE recordant_app PASSWORD '$APP_PASSWORD'" -c "ALTER ROLE recordant_worker PASSWORD '$WORKER_PASSWORD'"

# Without its grant on recordant_lookup, the owner cannot hand the sign-in
# lookup over: the migration must refuse, saying exactly what to run.
provisioner -c "REVOKE recordant_lookup FROM $OWNER"
if out=$(DATABASE_URL=$OWNER_URL cargo run --locked --quiet -- migrate 2>&1); then
  echo "The migration should have refused without the grant on recordant_lookup." >&2
  exit 1
fi
grep -q "recordant_lookup was created by another user" <<<"$out" || { echo "$out" >&2; exit 1; }
echo "Without its grant the migration refused, with instructions. Provisioning again..."
admin -c "DROP DATABASE $DB WITH (FORCE)"
provision
[[ $(admin -At -c "SELECT pg_has_role('$PROVISIONER', '$OWNER', 'USAGE')") == f ]] || { echo "The administrator still belongs to the schema owner after provisioning." >&2; exit 1; }
echo "Migrating as $OWNER (no SUPERUSER, no BYPASSRLS)..."
DATABASE_URL=$OWNER_URL cargo run --locked --quiet -- migrate

# Companies are created as production creates them (W1.1): by the app's own
# login, through the staff console's function. Forced row-level security
# stops even the schema owner from inserting a company directly.
echo "Creating two companies through the console, as the app's login..."
created=$(as_app -At \
  -c "SELECT console_create_company('01KC0000000000000000000ACM', 'Acme', 'Acme Inc.', '123456789000', 'acme')" \
  -c "SELECT console_create_company('01KC0000000000000000000BRV', 'Bravo', NULL, NULL, 'bravo')" \
  -c "SELECT count(*) FROM console_companies()")
[[ "$created" == $'t\nt\n2' ]] || { echo "The console did not create both companies as the app's login (got: $created)" >&2; exit 1; }
# And one's record is corrected the same way (D-264), here to what it was.
corrected=$(as_app -At \
  -c "SELECT console_correct_company('01KC0000000000000000000ACM', 'Acme', 'Acme Inc.', '123456789000', 'acme')" \
  -c "SELECT console_correct_company('01KC0000000000000000000ACM', 'Bravo', NULL, NULL, 'bravo')")
[[ "$corrected" == $'corrected\ntaken' ]] || { echo "The console did not correct a company as the app's login (got: $corrected)" >&2; exit 1; }

# The rest of the test data, written by the administrator.
admin_check_db <<'SQL'
INSERT INTO users (name, email, password, created_at, updated_at)
    VALUES ('Alice', 'alice@acme.test', 'x', now(), now()), ('Bob', 'bob@bravo.test', 'x', now(), now());
INSERT INTO memberships (company_id, user_id, role_id)
    SELECT c.id, u.id, r.id FROM companies c JOIN roles r ON r.company_id = c.id AND r.name = 'Admin', users u
        WHERE c.slug = 'acme' AND u.email = 'alice@acme.test'
    UNION ALL
    SELECT c.id, u.id, r.id FROM companies c JOIN roles r ON r.company_id = c.id AND r.name = 'Admin', users u
        WHERE c.slug = 'bravo' AND u.email = 'bob@bravo.test';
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
    IF (SELECT r.rolname FROM pg_proc p JOIN pg_roles r ON r.oid = p.proowner
        WHERE p.proname = 'user_companies') <> 'recordant_lookup' THEN
        RAISE EXCEPTION 'user_companies() is not owned by recordant_lookup';
    END IF;
    IF (SELECT r.rolname FROM pg_proc p JOIN pg_roles r ON r.oid = p.proowner
        WHERE p.proname = 'invitation_company') <> 'recordant_lookup' THEN
        RAISE EXCEPTION 'invitation_company() is not owned by recordant_lookup';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_proc p JOIN pg_roles r ON r.oid = p.proowner
               WHERE p.proname LIKE 'console\_%' AND r.rolname <> 'recordant_console')
       OR (SELECT count(*) FROM pg_proc WHERE proname LIKE 'console\_%') <> 13 THEN
        RAISE EXCEPTION 'the thirteen console functions are not all there and owned by recordant_console';
    END IF;
    IF (SELECT count(*) FROM pg_proc p JOIN pg_roles r ON r.oid = p.proowner
        WHERE p.proname IN ('blank_payloads', 'purge_trashed_document', 'purge_trashed_version', 'delete_this_company')
          AND r.rolname = 'recordant_purge') <> 4 THEN
        RAISE EXCEPTION 'the permanent delete functions are not all owned by recordant_purge';
    END IF;
    IF (SELECT count(*) FROM pg_proc p JOIN pg_roles r ON r.oid = p.proowner
        WHERE p.proname IN ('chain_text', 'chain_entry', 'chain_new_entries')
          AND r.rolname = 'recordant_chain') <> 3 THEN
        RAISE EXCEPTION 'the hash chain functions are not all owned by recordant_chain';
    END IF;
    IF (SELECT count(*) FROM pg_proc p JOIN pg_roles r ON r.oid = p.proowner
        WHERE p.proname IN ('documents_with', 'versions_with', 'words_are_in', 'page_with_most', 'count_search', 'measure_text')
          AND r.rolname = 'recordant_search') <> 6 THEN
        RAISE EXCEPTION 'the functions of search are not all owned by recordant_search';
    END IF;
    IF (SELECT r.rolname FROM pg_proc p JOIN pg_roles r ON r.oid = p.proowner
        WHERE p.proname = 'activity_people') IS DISTINCT FROM 'recordant_lookup' THEN
        RAISE EXCEPTION 'activity_people is not owned by recordant_lookup';
    END IF;
    IF (SELECT count(*) FROM roles) <> 6 THEN
        RAISE EXCEPTION 'the console did not give both companies their three preset roles';
    END IF;
    -- And each its General Folder, with Staff on Contribute and Viewer on
    -- View (W2.7, D-151).
    IF (SELECT count(*) FROM folders WHERE name = 'General' AND parent_id IS NULL AND acl_folder_id = id) <> 2
       OR (SELECT string_agg(r.name || ':' || g.level, ',' ORDER BY r.name)
           FROM folder_grants g JOIN roles r ON r.company_id = g.company_id AND r.id = g.role_id
           WHERE g.company_id = acme) IS DISTINCT FROM 'Staff:contribute,Viewer:view' THEN
        RAISE EXCEPTION 'the console did not give each company its General Folder and grants';
    END IF;

    -- The console's role reads no document content (D-095).
    SET LOCAL ROLE recordant_console;
    BEGIN
        PERFORM title FROM documents;
        RAISE EXCEPTION 'the console role read document titles';
    EXCEPTION WHEN insufficient_privilege THEN
        NULL;
    END;
    RESET ROLE;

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
    -- The switcher's names (W1.5), also as the app role in another company.
    SELECT array_agg(company_id::text) INTO found FROM user_companies(alice);
    IF found IS DISTINCT FROM ARRAY[acme] THEN
        RAISE EXCEPTION 'switcher lookup returned % (expected {%})', found, acme;
    END IF;
    SELECT count(*) INTO seen FROM memberships WHERE company_id = acme;
    IF seen <> 0 THEN
        RAISE EXCEPTION 'the app role in Bravo sees % of Acme''s memberships (expected 0)', seen;
    END IF;
    SELECT count(*) INTO seen FROM memberships;
    IF seen <> 1 THEN
        RAISE EXCEPTION 'the app role in Bravo sees % memberships (expected its own 1)', seen;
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

# The app's own login, as in production.
echo "Checking the app's database login..."
DATABASE_URL=$APP_URL cargo run --locked --quiet -- db:check-login
if out=$(DATABASE_URL=$OWNER_URL cargo run --locked --quiet -- db:check-login 2>&1); then
  echo "db:check-login accepted the schema owner as the app's login." >&2
  exit 1
fi
grep -q "is not recordant_app" <<<"$out" || { echo "$out" >&2; exit 1; }

refused_as_app() {
  local reason=$1 sql=$2 out
  if out=$(as_app -c "$sql" 2>&1); then
    echo "As the app's login this should have been refused ($reason): $sql" >&2
    exit 1
  fi
  grep -q "$reason" <<<"$out" || { echo "Refused for the wrong reason (expected $reason): $out" >&2; exit 1; }
}
refused_as_app "no company is set" "SELECT count(*) FROM memberships"
refused_as_app "permission denied to set role" "SET ROLE $OWNER"
refused_as_app "permission denied to set role" "SET ROLE recordant_console"
refused_as_app "permission denied to set role" "SET ROLE recordant_chain"
refused_as_app "permission denied to set role" "SET ROLE recordant_copy"
refused_as_app "permission denied to set role" "SET ROLE recordant_search"
refused_as_app "permission denied to set role" "SET ROLE recordant_purge"
refused_as_app "must be owner of table" "ALTER TABLE memberships NO FORCE ROW LEVEL SECURITY"
refused_as_app "permission denied for table companies" "INSERT INTO companies (id, name, slug) VALUES ('01KC0000000000000000000XYZ', 'x', 'x')"
seen=$(as_app -At -c "BEGIN" -c "SELECT set_config('app.company_id', '01KC0000000000000000000ACM', true)" -c "SELECT count(*) FROM memberships" -c "COMMIT" | sed -n 2p)
[[ "$seen" == 1 ]] || { echo "As the app's login in Acme, expected Acme's 1 membership, saw $seen" >&2; exit 1; }

# A save is on the disk before the app hears of it, on a server set to answer
# sooner, as OVHcloud's is (D-182).
admin -c "ALTER DATABASE $DB SET synchronous_commit = off"
[[ $(as_app -At -c "SHOW synchronous_commit") == on ]] || { echo "The app's login would be told a save is done before it is on the disk." >&2; exit 1; }

# The scan worker's own login (W3.5, D-189): safe, not the app's, held to one
# company at a time, and with no way to what signs people in.
echo "Checking the scan worker's database login..."
DATABASE_URL=$WORKER_URL cargo run --locked --quiet -- db:check-login --worker
if out=$(DATABASE_URL=$APP_URL cargo run --locked --quiet -- db:check-login --worker 2>&1); then
  echo "db:check-login accepted the app's login as the scan worker's." >&2
  exit 1
fi
grep -q "is not recordant_worker" <<<"$out" || { echo "$out" >&2; exit 1; }
refused_as_worker() {
  local reason=$1 sql=$2 out
  if out=$(as_worker -c "$sql" 2>&1); then
    echo "As the scan worker's login this should have been refused ($reason): $sql" >&2
    exit 1
  fi
  grep -q "$reason" <<<"$out" || { echo "Refused for the wrong reason (expected $reason): $out" >&2; exit 1; }
}
refused_as_worker "permission denied for table users" "SELECT password FROM users"
refused_as_worker "permission denied for table users" "SELECT mfa_secret FROM users"
refused_as_worker "permission denied for table sessions" "SELECT payload FROM sessions"
refused_as_worker "permission denied for function user_company_ids" "SELECT user_company_ids(1)"
refused_as_worker "permission denied to set role" "SET ROLE recordant_app"
refused_as_worker "permission denied to set role" "SET ROLE $OWNER"
refused_as_worker "must be owner of table" "ALTER TABLE jobs DISABLE ROW LEVEL SECURITY"
refused_as_worker "no company is set" "SELECT count(user_id) FROM memberships"
seen=$(as_worker -At -c "BEGIN" -c "SELECT set_config('app.company_id', '01KC0000000000000000000ACM', true)" -c "SELECT count(user_id) FROM memberships" -c "COMMIT" | sed -n 2p)
[[ "$seen" == 1 ]] || { echo "As the scan worker's login in Acme, expected Acme's 1 membership, saw $seen" >&2; exit 1; }
as_app -c "INSERT INTO jobs (queue, payload, available_at, created_at) VALUES ('scan', 'a file', now(), now()), ('mail', 'a link', now(), now())"
seen=$(as_worker -At -c "SELECT string_agg(payload, ',') FROM jobs")
[[ "$seen" == "a file" ]] || { echo "The scan worker's login should see its own queue alone, saw '$seen'" >&2; exit 1; }
seen=$(as_app -At -c "SELECT count(*) FROM jobs")
[[ "$seen" == 2 ]] || { echo "The app's login should see both queues, saw $seen jobs" >&2; exit 1; }
as_app -c "DELETE FROM jobs"
[[ $(as_worker -At -c "SHOW synchronous_commit") == on ]] || { echo "The scan worker's login would be told a save is done before it is on the disk." >&2; exit 1; }

# users (W1.11): sign-in finds anyone before a company is chosen; inside a
# company only its members are visible.
found=$(as_app -At -c "SELECT email FROM users WHERE email = 'bob@bravo.test'")
[[ "$found" == bob@bravo.test ]] || { echo "As the app's login with no company, sign-in could not find bob@bravo.test (got '$found')" >&2; exit 1; }
seen=$(as_app -At -c "BEGIN" -c "SELECT set_config('app.company_id', '01KC0000000000000000000ACM', true)" -c "SELECT string_agg(email, ',' ORDER BY email) FROM users" -c "COMMIT" | sed -n 2p)
[[ "$seen" == alice@acme.test ]] || { echo "As the app's login in Acme, expected only Acme's users, saw '$seen'" >&2; exit 1; }

# Invitations (W1.4): our staff invite a new company's first admin through
# the console, as the app's login; a company with members is refused; the
# link's token then names the company through the sign-in lookup.
admin_check_db <<'SQL'
INSERT INTO users (name, email, password, is_staff, created_at, updated_at)
    VALUES ('Sam', 'sam@recordant.test', 'x', true, now(), now());
SQL
invited=$(as_app -At \
  -c "SELECT console_create_company('01KC0000000000000000000CRM', 'Carmen', NULL, NULL, 'carmen')" \
  -c "SELECT console_invite_first_admin('01KC0000000000000000000CRM', '01KC0000000000000000000NVT', 'maria@example.test', 'Maria', repeat('a', 64), (SELECT id FROM users WHERE email = 'sam@recordant.test'), now(), now() + interval '7 days')" \
  -c "SELECT console_invite_first_admin('01KC0000000000000000000ACM', '01KC0000000000000000000NV2', 'joe@example.test', 'Joe', repeat('b', 64), (SELECT id FROM users WHERE email = 'sam@recordant.test'), now(), now() + interval '7 days')" \
  -c "SELECT invitation_company(repeat('a', 64))" \
  -c "SELECT count(*) FROM console_admin_invitations()")
[[ "$invited" == $'t\nsent\nhas_members\n01KC0000000000000000000CRM\n1' ]] || { echo "The console's first-admin invitation did not work as the app's login (got: $invited)" >&2; exit 1; }
refused_as_app "no company is set" "SELECT count(*) FROM invitations"

# Folders (W2.7, D-151): two moves at the same moment, each putting one
# Folder inside the other, cannot both succeed. Moves in a company take
# turns, so the second sees the first and refuses; without that, each would
# check the tree as it was and together they would make a loop.
ACME=01KC0000000000000000000ACM
in_acme() { as_app -At -c "BEGIN" -c "SELECT set_config('app.company_id', '$ACME', true)" "$@" -c "COMMIT"; }
in_acme -c "INSERT INTO folders (company_id, id, name) VALUES ('$ACME', '01KC000000000000000000FDRA', 'Leases'), ('$ACME', '01KC000000000000000000FDRB', 'Permits')" >/dev/null
in_acme -c "UPDATE folders SET parent_id = '01KC000000000000000000FDRB' WHERE id = '01KC000000000000000000FDRA'" -c "SELECT pg_sleep(2)" >/dev/null &
first=$!
sleep 0.5
if out=$(in_acme -c "UPDATE folders SET parent_id = '01KC000000000000000000FDRA' WHERE id = '01KC000000000000000000FDRB'" 2>&1); then
  wait "$first" || true
  echo "Two moves at the same moment put two Folders inside each other." >&2
  exit 1
fi
wait "$first"
grep -q "a Folder cannot go inside itself" <<<"$out" || { echo "The second move was refused for the wrong reason: $out" >&2; exit 1; }
placed=$(admin_check_db -At -c "SELECT string_agg(name || ':' || coalesce(parent_id, '-'), ',' ORDER BY name) FROM folders WHERE company_id = '$ACME' AND name IN ('Leases', 'Permits')")
[[ "$placed" == "Leases:01KC000000000000000000FDRB,Permits:-" ]] || { echo "After the two moves the Folders stand as $placed" >&2; exit 1; }

# Version states (W2.2, D-150): two people marking different Versions of
# one Document Official at the same moment. Markings on a Document take
# turns, so both succeed and the later wins: exactly one Official, the other
# two Superseded. Without the turns, the second would check the states as
# they were and the database would refuse it.
DOC=01KC000000000000000000DCA1
admin_check_db -c "INSERT INTO documents (company_id, id, title, status, folder_id, document_type_id) SELECT '$ACME', '$DOC', 'Lease', 'filed', '01KC000000000000000000FDRA', t.id FROM document_types t WHERE t.company_id = '$ACME' AND t.preset_key = 'contract'" >/dev/null
for n in 1 2 3; do
  in_acme -c "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename) VALUES ('$ACME', '01KC0000000000000000000VR$n', (SELECT storage_folder || '/k' FROM companies WHERE id = '$ACME'), repeat('a', 64), 1, 'application/pdf', 'lease.pdf')" \
    -c "INSERT INTO versions (company_id, id, document_id) VALUES ('$ACME', '01KC0000000000000000000VR$n', '$DOC')" >/dev/null
done
mark() { in_acme -c "UPDATE version_states SET state = 'official' WHERE version_id = '01KC0000000000000000000VR$1'" "${@:2}"; }
mark 1 >/dev/null
mark 2 -c "SELECT pg_sleep(2)" >/dev/null &
first=$!
sleep 0.5
if ! out=$(mark 3 2>&1); then
  wait "$first" || true
  echo "Two markings at the same moment did not both succeed: $out" >&2
  exit 1
fi
wait "$first"
states=$(admin_check_db -At -c "SELECT string_agg(right(version_id, 1) || ':' || state, ',' ORDER BY version_id) FROM version_states WHERE document_id = '$DOC'")
[[ "$states" == "1:superseded,2:superseded,3:official" ]] || { echo "After two markings at once the Versions stand as $states" >&2; exit 1; }

# Document types (W2.3, D-153): two admins naming types alike at the same
# moment. Name checks in a company take turns, so the second sees the first
# and is refused; without the turns, both would be saved.
add_type() { in_acme -c "INSERT INTO document_types (company_id, id, name, aliases) VALUES ('$ACME', '01KC0000000000000000000DT$1', '$2', '{$3}')" "${@:4}"; }
add_type 1 'Waybill' '' -c "SELECT pg_sleep(2)" >/dev/null &
first=$!
sleep 0.5
if out=$(add_type 2 'Delivery note' 'WAYBILL' 2>&1); then
  wait "$first" || true
  echo "Two types named alike at the same moment were both saved" >&2
  exit 1
fi
wait "$first"
grep -q "another Document type is already called Waybill" <<<"$out" || { echo "The second type was refused for the wrong reason: $out" >&2; exit 1; }

# Trash and permanent delete (W2.10, D-155), as the app's login. Two people
# moving a Document's last two Versions to Trash at the same moment: they
# take turns, so the second is refused; without the turns, both would go.
# Then the Document is purged through recordant_purge's function, which an
# ordinary owner made, and only once it is in Trash.
DOC2=01KC000000000000000000DCA2
ALICE=$(admin_check_db -At -c "SELECT id FROM users WHERE email = 'alice@acme.test'")
admin_check_db -c "INSERT INTO documents (company_id, id, title, status, folder_id, document_type_id) SELECT company_id, '$DOC2', 'Deed', status, folder_id, document_type_id FROM documents WHERE id = '$DOC'" >/dev/null
for n in 4 5; do
  in_acme -c "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename) VALUES ('$ACME', '01KC0000000000000000000VR$n', (SELECT storage_folder || '/k$n' FROM companies WHERE id = '$ACME'), repeat('a', 64), 1, 'application/pdf', 'deed.pdf')" \
    -c "INSERT INTO versions (company_id, id, document_id) VALUES ('$ACME', '01KC0000000000000000000VR$n', '$DOC2')" >/dev/null
done
trash_one() { in_acme -c "UPDATE version_states SET trashed_at = now(), trashed_by = $ALICE WHERE version_id = '01KC0000000000000000000VR$1'" "${@:2}"; }
trash_one 4 -c "SELECT pg_sleep(2)" >/dev/null &
first=$!
sleep 0.5
if out=$(trash_one 5 2>&1); then
  wait "$first" || true
  echo "Two moves to Trash at the same moment left a Document with no Version." >&2
  exit 1
fi
wait "$first"
grep -q "the last Version not in Trash stays" <<<"$out" || { echo "The second move to Trash was refused for the wrong reason: $out" >&2; exit 1; }
# Without its entry for the ledger outside, nothing goes for good (W7.4).
NOTED="INSERT INTO deletions_due (company_id, id, kind, item_id, category) VALUES ('$ACME', '01KC0000000000000000000DV1', 'document', '$DOC2', 'clean_up'); "
purge() { in_acme -c "${1-$NOTED}SELECT storage_key FROM purge_trashed_document('$DOC2', false)"; }
if out=$(purge 2>&1); then
  echo "A Document that is not in Trash was deleted permanently." >&2
  exit 1
fi
grep -q "only what is in Trash, or was out of the Inbox for 30 days, can be deleted permanently" <<<"$out" || { echo "The permanent delete was refused for the wrong reason: $out" >&2; exit 1; }
in_acme -c "UPDATE documents SET trashed_at = now(), trashed_by = $ALICE WHERE id = '$DOC2'" >/dev/null
if out=$(purge "" 2>&1) || ! grep -q "a permanent delete is kept outside the database too" <<<"$out"; then
  echo "A permanent delete without its entry for the ledger was not refused: $out" >&2
  exit 1
fi
keys=$(purge | grep -oE '/k[0-9]$' | sort | paste -sd,)
left=$(admin_check_db -At -c "SELECT (SELECT count(*) FROM documents WHERE id = '$DOC2') + (SELECT count(*) FROM versions WHERE document_id = '$DOC2')")
[[ "$keys" == "/k4,/k5" && "$left" == 0 ]] || { echo "The permanent delete as the app's login gave the files '$keys' and left $left rows" >&2; exit 1; }

# The hash chain (W5.1, D-161), with real commits as the app's login. Two
# people writing to one company's log at the same moment take turns, so each
# link follows the other; an entry left out of the chain cannot be
# committed; the check finds a change made by someone with full access.
echo "Checking the hash chain..."
log_entry() { in_acme -c "SELECT activity_add('$ACME', '01KC00000000000000000CHN0$1', NULL, 'folder.renamed', 'folder', NULL, '{\"new\": \"$1\"}')" "${@:2}"; }
log_entry 1 -c "SELECT chain_new_entries()" -c "SELECT pg_sleep(2)" >/dev/null &
first=$!
sleep 0.5
log_entry 2 -c "SELECT chain_new_entries()" >/dev/null
wait "$first"
if out=$(log_entry 3 2>&1); then
  echo "An Activity log entry was committed without its link in the hash chain." >&2
  exit 1
fi
grep -q "activity_log_is_chained" <<<"$out" || { echo "The entry without a link was refused for the wrong reason: $out" >&2; exit 1; }
order=$(admin_check_db -At -c "SELECT string_agg(right(entry_id, 1), ',' ORDER BY position) FROM activity_chain WHERE company_id = '$ACME'")
[[ "$order" == "1,2" ]] || { echo "Two entries at the same moment are linked as '$order' (expected 1,2)" >&2; exit 1; }
DATABASE_URL=$APP_URL cargo run --locked --quiet -- activity:verify >/dev/null
admin_check_db -c "SET session_replication_role = replica; UPDATE activity_log SET action = 'folder.deleted' WHERE id = '01KC00000000000000000CHN01'"
if out=$(DATABASE_URL=$APP_URL cargo run --locked --quiet -- activity:verify "$ACME" 2>&1); then
  echo "activity:verify did not find a changed entry." >&2
  exit 1
fi
grep -q "BROKEN at entry 1 (01KC00000000000000000CHN01): it was changed" <<<"$out" || { echo "activity:verify failed for the wrong reason: $out" >&2; exit 1; }

# A company that leaves (W7.3, D-200), with real commits as the app's login:
# read-only from the end of its contract, deleted no sooner than 30 days after
# it, and then nothing of it is left but its own row.
echo "Checking a company that leaves..."
RENAME="UPDATE folders SET name = 'Contracts' WHERE id = '01KC000000000000000000FDRA'"
leaves() { as_app -At -c "SELECT console_set_leaving('$ACME', NULL)" -c "SELECT console_set_leaving('$ACME', now() - interval '$1')" >/dev/null; }
leaves "29 days"
if out=$(in_acme -c "$RENAME" 2>&1) || ! grep -q "the company is leaving, and its records are read-only" <<<"$out"; then
  echo "A company that is leaving could still change its records: $out" >&2
  exit 1
fi
GOES="INSERT INTO deletions_due (company_id, id, kind, item_id, category) VALUES ('$ACME', '01KC0000000000000000000DV9', 'company', '$ACME', 'disposal'); SELECT delete_this_company()"
if out=$(in_acme -c "$GOES" 2>&1) || ! grep -q "a company is deleted 30 days after its contract ended" <<<"$out"; then
  echo "A company was deleted before its 30 days were over: $out" >&2
  exit 1
fi
leaves "30 days"
others() { admin_check_db -At -c "SELECT (SELECT count(*) FROM memberships WHERE company_id <> '$ACME') || ',' || (SELECT count(*) FROM folders WHERE company_id <> '$ACME') || ',' || (SELECT count(*) FROM roles WHERE company_id <> '$ACME')"; }
before=$(others)
in_acme -c "$GOES" >/dev/null
left=$(admin_check_db -At -c "SELECT (SELECT count(*) FROM documents WHERE company_id = '$ACME') + (SELECT count(*) FROM folders WHERE company_id = '$ACME') + (SELECT count(*) FROM activity_log WHERE company_id = '$ACME') + (SELECT count(*) FROM memberships WHERE company_id = '$ACME')")
[[ "$left" == 0 && "$(others)" == "$before" ]] || { echo "Deleting a company left $left of its rows, and the others went from $before to $(others)" >&2; exit 1; }

echo "Managed PostgreSQL check passed: roles provisioned without a superuser, migrations as an ordinary user, isolation and sign-in lookup hold, users are scoped to their company, the console invites first admins, no company means an error, the app's login cannot escape, what it saves is on the disk before it hears so, two Folder moves at once cannot make a loop, two markings at once leave one Official Version, two types named alike at once are refused, and only what is in Trash is deleted permanently, never a Document's last Version by two moves at once, and every Activity log entry is linked to its company's hash chain, one at a time, and a company that leaves is read-only for 30 days and then gone whole."
