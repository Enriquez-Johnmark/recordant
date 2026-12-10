-- user_company_ids() reads memberships before any company is set. memberships
-- has forced row-level security, so the function's owner must be allowed to
-- read it.
--
-- Until now the owner was whoever ran the migrations. In development and CI
-- that is a superuser, which skips row-level security, so the function worked.
-- On managed PostgreSQL the migrating user is an ordinary role, so the function
-- returned no rows and nobody could open their company after signing in.
--
-- A dedicated role now owns the function. It cannot log in, has no special
-- powers, and may read only the two columns the lookup needs.

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'recordant_lookup') THEN
        BEGIN
            CREATE ROLE recordant_lookup NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE;
        EXCEPTION WHEN unique_violation OR duplicate_object THEN
            NULL; -- another database on this server created it at the same moment
        END;
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_roles
        WHERE rolname = 'recordant_lookup' AND (rolsuper OR rolbypassrls OR rolcanlogin)
    ) THEN
        RAISE EXCEPTION 'role recordant_lookup exists with SUPERUSER, BYPASSRLS or LOGIN; refusing to continue';
    END IF;
    -- An ordinary role may hand ownership only to a role it can switch to.
    -- INHERIT FALSE: it may switch, but does not pick up the lookup policy.
    -- If another user created the role (a second environment on the same
    -- server), only an administrator can grant it: say exactly what to run.
    IF NOT (SELECT rolsuper FROM pg_roles WHERE rolname = current_user)
       AND NOT pg_has_role(current_user, 'recordant_lookup', 'SET') THEN
        BEGIN
            EXECUTE format('GRANT recordant_lookup TO %I WITH INHERIT FALSE, SET TRUE', current_user);
        EXCEPTION WHEN insufficient_privilege THEN
            RAISE EXCEPTION 'role recordant_lookup was created by another user, so % cannot take it on', current_user
                USING HINT = format('A database administrator must run once: GRANT recordant_lookup TO %I WITH INHERIT FALSE, SET TRUE', current_user);
        END;
    END IF;
END
$$;

GRANT USAGE ON SCHEMA public TO recordant_lookup;
GRANT SELECT (company_id, user_id) ON memberships TO recordant_lookup;
CREATE POLICY user_company_lookup ON memberships
    FOR SELECT TO recordant_lookup
    USING (true);

-- PostgreSQL hands a function only to a role that may create objects in its
-- schema (superusers skip this check). Allow it for the hand-over, then take it
-- back, so the lookup role ends with no CREATE right.
GRANT CREATE ON SCHEMA public TO recordant_lookup;
ALTER FUNCTION user_company_ids(bigint) OWNER TO recordant_lookup;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;
