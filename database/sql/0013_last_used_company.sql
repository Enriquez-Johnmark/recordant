-- W1.5 (D-146): after signing in, a person in several companies lands in the
-- company they worked in last. Each membership keeps when its company was
-- last switched into; it stays empty until the first switch, and the oldest
-- company comes first among those never used, as before.
ALTER TABLE memberships ADD COLUMN last_used_at timestamptz;

-- The sign-in lookup orders by it, so its role may read that one column too.
-- The lookup role owns user_company_ids(), so it replaces it, as in 0009.
--
-- The switcher lists the person's other companies by name. Each company row
-- is visible only inside its own company, so a page would need a transaction
-- per company to name them; user_companies() reads the names of the person's
-- own active companies in one query instead, and nothing else.
GRANT SELECT (last_used_at) ON memberships TO recordant_lookup;
GRANT SELECT (name) ON companies TO recordant_lookup;
GRANT CREATE ON SCHEMA public TO recordant_lookup;
SET LOCAL ROLE recordant_lookup;
CREATE OR REPLACE FUNCTION user_company_ids(p_user_id bigint) RETURNS TABLE (company_id varchar(26))
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT m.company_id
    FROM memberships m
    JOIN companies c ON c.id = m.company_id
    WHERE m.user_id = p_user_id AND c.status = 'active'
    ORDER BY m.last_used_at DESC NULLS LAST, m.company_id
$$;
CREATE FUNCTION user_companies(p_user_id bigint) RETURNS TABLE (company_id varchar(26), name text)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT c.id, c.name
    FROM memberships m
    JOIN companies c ON c.id = m.company_id
    WHERE m.user_id = p_user_id AND c.status = 'active'
    ORDER BY lower(c.name), c.id
$$;
RESET ROLE;
REVOKE ALL ON FUNCTION user_companies(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION user_companies(bigint) TO recordant_app;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;
