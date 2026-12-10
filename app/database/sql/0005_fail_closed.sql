-- Fail closed (W1.2, F1.8): a company query with no company set is an error,
-- not an empty answer. An empty answer looks like "no documents yet" and can
-- hide a missing company guard for a long time; an error is seen at once.
--
-- The check is in app_company_id(), which every company policy calls. It runs
-- when a row is read or written, so a query that touches no row (an empty
-- table) still returns nothing rather than an error.
CREATE OR REPLACE FUNCTION app_company_id() RETURNS text
    LANGUAGE plpgsql STABLE
    AS $$
DECLARE
    company text := nullif(current_setting('app.company_id', true), '');
BEGIN
    IF company IS NULL THEN
        RAISE EXCEPTION 'no company is set for this transaction'
            USING ERRCODE = 'insufficient_privilege',
                  HINT = 'Run company queries inside tenancy::within.';
    END IF;
    RETURN company;
END
$$;

-- The company policies apply to the roles that work inside a company: the web
-- app and the purge role. Other roles get no policy at all on these tables, so
-- row-level security (forced) gives them nothing:
-- - the schema owner, who runs migrations, sees and writes no company rows;
-- - the lookup role keeps its own narrow policy on memberships, and never
--   reaches app_company_id(), whose error would otherwise stop sign-in.
DO $$
DECLARE
    table_name text;
BEGIN
    FOREACH table_name IN ARRAY ARRAY['companies', 'memberships', 'documents', 'document_versions', 'audit_log', 'uploads'] LOOP
        EXECUTE format('ALTER POLICY company_isolation ON %I TO recordant_app, recordant_purge', table_name);
    END LOOP;
END
$$;
