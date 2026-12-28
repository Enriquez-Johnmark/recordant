-- Provisioning: what an administrator sets up once per PostgreSQL server and
-- environment, before the first migration (W1.2, spike follow-up 3).
--
--   psql "$ADMIN_URL" -v owner=recordant_owner -v database=recordant -f database/provision.sql
--
-- Afterwards, set each login's password (never on the command line):
--   psql "$ADMIN_URL" -c '\password recordant_app'
--   psql "$ADMIN_URL" -c '\password recordant_worker'
--
-- It creates:
-- - the schema owner (:owner), which runs migrations. Ordinary: no SUPERUSER,
--   BYPASSRLS, CREATEROLE or CREATEDB. It owns the database and its tables,
--   and forced row-level security keeps it out of company rows.
-- - recordant_app, the ONLY role the web app logs in as. It owns nothing,
--   belongs to no other role, and every company table holds it to row-level
--   security. `cargo run -- db:check-login` verifies this.
-- - recordant_worker, the ONLY role the scan worker logs in as (W3.5, D-189):
--   the same, with the few rights its jobs need.
--   `cargo run -- db:check-login --worker` verifies this.
-- - recordant_purge (permanent delete, W2.10), recordant_lookup,
--   recordant_console (the staff console's functions, W1.1) and
--   recordant_chain (the Activity log's hash chain, W5.1), recordant_copy
--   (the Security log's copy, W5.5) and recordant_search (looking words up,
--   W4.4), which never log in.
--
-- The administrator needs CREATEROLE and CREATEDB, not SUPERUSER: managed
-- PostgreSQL gives nobody that.
--
-- Safe to run again: it only creates what is missing and resets the powers of
-- what exists. Migrations create the Recordant roles themselves when the
-- migrating user may (development); in production they find them here.

\set ON_ERROR_STOP on

SELECT format('CREATE ROLE %I LOGIN', :'owner')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = :'owner') \gexec
SELECT format('CREATE ROLE %I LOGIN', name)
FROM unnest(ARRAY['recordant_app', 'recordant_worker']) AS name
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = name) \gexec
SELECT format('CREATE ROLE %I', name)
FROM unnest(ARRAY['recordant_purge', 'recordant_lookup', 'recordant_console', 'recordant_chain', 'recordant_copy', 'recordant_search']) AS name
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = name) \gexec

-- Takes away every power these roles should not have. Only what is wrong is
-- changed: on managed PostgreSQL even the administrator is no superuser, and
-- may not name SUPERUSER at all, not even to say NOSUPERUSER. Should a role
-- have that power there, this stops with an error.
SELECT format('ALTER ROLE %I %s', r.rolname, power.taken)
FROM pg_roles r
CROSS JOIN LATERAL (VALUES
    ('NOSUPERUSER', r.rolsuper),
    ('NOBYPASSRLS', r.rolbypassrls),
    ('NOCREATEROLE', r.rolcreaterole),
    ('NOCREATEDB', r.rolcreatedb),
    ('LOGIN', r.rolname IN ('recordant_app', 'recordant_worker') AND NOT r.rolcanlogin),
    ('NOLOGIN', r.rolname NOT IN (:'owner', 'recordant_app', 'recordant_worker') AND r.rolcanlogin)
) AS power (taken, wrong)
WHERE power.wrong
  AND r.rolname IN (:'owner', 'recordant_app', 'recordant_worker', 'recordant_purge', 'recordant_lookup', 'recordant_console', 'recordant_chain', 'recordant_copy', 'recordant_search') \gexec

-- What the app was told is saved is on the disk: a server may be set to answer
-- before that (OVHcloud's managed PostgreSQL is), and a crash would then lose
-- Documents and log entries people had seen saved (D-182).
ALTER ROLE :"owner" SET synchronous_commit = on;
ALTER ROLE recordant_app SET synchronous_commit = on;
ALTER ROLE recordant_worker SET synchronous_commit = on;

-- The owner hands the sign-in lookup functions to recordant_lookup, the
-- staff console's functions to recordant_console, permanent delete's to
-- recordant_purge, the hash chain's to recordant_chain, the Security log's
-- copy's to recordant_copy and search's to recordant_search, during
-- migrations, so it may switch to those roles, but does not inherit their
-- policies.
GRANT recordant_lookup TO :"owner" WITH INHERIT FALSE, SET TRUE;
GRANT recordant_console TO :"owner" WITH INHERIT FALSE, SET TRUE;
GRANT recordant_purge TO :"owner" WITH INHERIT FALSE, SET TRUE;
GRANT recordant_chain TO :"owner" WITH INHERIT FALSE, SET TRUE;
GRANT recordant_copy TO :"owner" WITH INHERIT FALSE, SET TRUE;
GRANT recordant_search TO :"owner" WITH INHERIT FALSE, SET TRUE;

-- An administrator who is no superuser must belong to the owner to give it a
-- database and set who may connect. Taken back at the end.
SELECT format('GRANT %I TO CURRENT_USER WITH INHERIT TRUE, SET TRUE', :'owner')
WHERE NOT (SELECT rolsuper FROM pg_roles WHERE rolname = current_user) \gexec

SELECT format('CREATE DATABASE %I OWNER %I', :'database', :'owner')
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = :'database') \gexec

-- Only the owner, the app and the scan worker may connect.
REVOKE ALL ON DATABASE :"database" FROM PUBLIC;
GRANT CONNECT ON DATABASE :"database" TO :"owner", recordant_app, recordant_worker;

SELECT format('REVOKE %I FROM CURRENT_USER', :'owner')
WHERE NOT (SELECT rolsuper FROM pg_roles WHERE rolname = current_user) \gexec

-- Where the server writes down every statement (W11.7, D-223;
-- infrastructure/site/database.json), it does so for whoever signs in. Of the
-- app and the worker only what neither ever does, a change of roles, rights
-- or tables: what they do all day is in our own logs, and would fill it.
SELECT format('ALTER ROLE %I SET log_statement = ddl', name)
FROM unnest(ARRAY['recordant_app', 'recordant_worker']) AS name
WHERE current_setting('log_statement') = 'all' \gexec
