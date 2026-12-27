-- What each company uses, for our staff's console (W7.2, D-207).
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- A file two Versions share (D-194) takes its space once.
GRANT SELECT (storage_key) ON original_files TO recordant_console;
GRANT SELECT ON pages_read TO recordant_console;
CREATE POLICY console_counts ON pages_read
    FOR SELECT TO recordant_console
    USING (true);

GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;

CREATE OR REPLACE FUNCTION console_companies()
    RETURNS TABLE (id varchar(26), name text, legal_name text, tin text, status text,
                   suspended_at timestamptz, created_at timestamptz,
                   members bigint, stored_bytes bigint, leaving_at timestamptz, deleted_at timestamptz)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT c.id, c.name, c.legal_name, c.tin, c.status, c.suspended_at, c.created_at,
           (SELECT count(*) FROM memberships m WHERE m.company_id = c.id AND m.deactivated_at IS NULL),
           (SELECT coalesce(sum(f.size_bytes), 0)::bigint
            FROM (SELECT DISTINCT o.storage_key, o.size_bytes FROM original_files o WHERE o.company_id = c.id) f),
           c.leaving_at, c.deleted_at
    FROM companies c
    ORDER BY lower(c.name), c.id
$$;

-- The pages each company had read from pictures in the month that starts on
-- `p_month`.
CREATE FUNCTION console_pages_read(p_month date)
    RETURNS TABLE (company_id varchar(26), pages bigint)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT p.company_id, p.pages FROM pages_read p WHERE p.month = p_month
$$;
REVOKE ALL ON FUNCTION console_pages_read(date) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION console_pages_read(date) TO recordant_app;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;
