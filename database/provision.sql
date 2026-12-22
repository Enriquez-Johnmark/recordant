-- Provisioning: what an administrator sets up once per PostgreSQL server and
-- environment, before the first migration (W1.2, spike follow-up 3).
--
--   psql "$ADMIN_URL" -v owner=recordant_owner -v database=recordant -f database/provision.sql
--
-- Afterwards, set the app's password (never on the command line):
--   psql "$ADMIN_URL" -c '\password recordant_app'
--
-- It creates:
-- - the schema owner (:owner), which runs migrations. Ordinary: no SUPERUSER,
--   BYPASSRLS, CREATEROLE or CREATEDB. It owns the database and its tables,
--   and forced row-level security keeps it out of company rows.
-- - recordant_app, the ONLY role the web app and worker log in as. It owns
--   nothing, belongs to no other role, and every company table holds it to
--   row-level security. `cargo run -- db:check-login` verifies this.
-- - recordant_purge (permanent delete, W2.10), recordant_lookup,
--   recordant_console (the staff console's functions, W1.1) and
--   recordant_chain (the Activity log's hash chain, W5.1), which never log
--   in.
--
-- Safe to run again: it only creates what is missing and resets the powers of
-- what exists. Migrations create the Recordant roles themselves when the
-- migrating user may (development); in production they find them here.

\set ON_ERROR_STOP on

SELECT format('CREATE ROLE %I LOGIN', :'owner')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = :'owner') \gexec
ALTER ROLE :"owner" NOSUPERUSER NOBYPASSRLS NOCREATEROLE NOCREATEDB;

SELECT 'CREATE ROLE recordant_app'
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'recordant_app') \gexec
ALTER ROLE recordant_app LOGIN NOSUPERUSER NOBYPASSRLS NOCREATEROLE NOCREATEDB;

SELECT format('CREATE ROLE %I', name)
FROM unnest(ARRAY['recordant_purge', 'recordant_lookup', 'recordant_console', 'recordant_chain']) AS name
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = name) \gexec
ALTER ROLE recordant_purge NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEROLE NOCREATEDB;
ALTER ROLE recordant_lookup NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEROLE NOCREATEDB;
ALTER ROLE recordant_console NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEROLE NOCREATEDB;
ALTER ROLE recordant_chain NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEROLE NOCREATEDB;

-- The owner hands the sign-in lookup functions to recordant_lookup, the
-- staff console's functions to recordant_console, permanent delete's to
-- recordant_purge and the hash chain's to recordant_chain, during
-- migrations, so it may switch to those roles, but does not inherit their
-- policies.
GRANT recordant_lookup TO :"owner" WITH INHERIT FALSE, SET TRUE;
GRANT recordant_console TO :"owner" WITH INHERIT FALSE, SET TRUE;
GRANT recordant_purge TO :"owner" WITH INHERIT FALSE, SET TRUE;
GRANT recordant_chain TO :"owner" WITH INHERIT FALSE, SET TRUE;

SELECT format('CREATE DATABASE %I OWNER %I', :'database', :'owner')
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = :'database') \gexec

-- Only the owner and the app may connect.
REVOKE ALL ON DATABASE :"database" FROM PUBLIC;
GRANT CONNECT ON DATABASE :"database" TO :"owner", recordant_app;
