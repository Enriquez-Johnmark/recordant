-- Someone may belong to a company without working in it: through its client
-- portal (W12.2, D-250). What asks "do they belong to another company too?"
-- counts that as well (D-261).
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

GRANT CREATE ON SCHEMA public TO recordant_lookup;
SET LOCAL ROLE recordant_lookup;

-- 1. Whether someone belongs to a company other than the current one: as one
--    of its people or through its client portal, and also while that company is
--    suspended, for it may be opened again. It says yes or no, never which.
CREATE FUNCTION belongs_elsewhere(p_user bigint) RETURNS boolean
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT EXISTS (SELECT 1 FROM memberships m
                   WHERE m.user_id = p_user AND m.company_id <> app_company_id() AND m.deactivated_at IS NULL)
        OR EXISTS (SELECT 1 FROM outside_people p
                   WHERE p.user_id = p_user AND p.company_id <> app_company_id() AND p.ended_at IS NULL)
$$;
REVOKE ALL ON FUNCTION belongs_elsewhere(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION belongs_elsewhere(bigint) TO recordant_app;

-- 2. Whose account ends with this company (D-200): its people and those with
--    its client portal, ended ones too, who belong to no other. Someone another
--    company deactivated can be let in there again, so their account stays;
--    access through a portal that ended never comes back.
--    It is asked with no company set, for inside one the accounts of people
--    outside are not to be seen.
-- Only `company:delete` and `restore:finish` ask it, which nobody runs during a
-- release; one that is running stops, and nothing is deleted.
-- squawk-ignore ban-drop-function
DROP FUNCTION people_of_this_company_alone();
CREATE FUNCTION people_of_company_alone(p_company varchar(26)) RETURNS TABLE (user_id bigint)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT u.user_id
    FROM (SELECT m.user_id FROM memberships m WHERE m.company_id = p_company
          UNION
          SELECT p.user_id FROM outside_people p WHERE p.company_id = p_company AND p.user_id IS NOT NULL) u
    WHERE NOT EXISTS (SELECT 1 FROM memberships o WHERE o.user_id = u.user_id AND o.company_id <> p_company)
      AND NOT EXISTS (SELECT 1 FROM outside_people o
                      WHERE o.user_id = u.user_id AND o.company_id <> p_company AND o.ended_at IS NULL)
    ORDER BY u.user_id
$$;
REVOKE ALL ON FUNCTION people_of_company_alone(varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION people_of_company_alone(varchar) TO recordant_app;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;
