-- users by company (W1.11, D-052, F1.14): inside a company's transaction the
-- app role sees only that company's members.
--
-- users is the framework's table and has no company_id: one person can belong
-- to several companies, and sign-in, the session and MFA read it before any
-- company is chosen. So the policy has two cases:
--
-- - No company set (sign-in, outside tenancy::within): every row, as before.
--   Semgrep (recordant.users-outside-the-guard-only-for-sign-in) keeps such
--   queries in the sign-in code.
-- - A company set (inside tenancy::within): only members of that company. A
--   careless "list the users" in a company page cannot show another company's
--   people, and cannot read, count or change them.
--
-- The check is a PL/pgSQL function, not an expression in the policy. In the
-- policy, PostgreSQL's planner evaluates app_company_id() while estimating the
-- membership subquery, before any CASE or OR could skip it, so sign-in failed
-- with "no company is set" (found by tests/tenancy.rs). The planner does not
-- look inside a PL/pgSQL function, and the function returns before reading
-- memberships when no company is set. tenancy::within clears the setting to ''
-- at its end, which counts as not set.
--
-- Forced, like the company tables: the schema owner has no policy and sees no
-- users. Migrations do not read user rows.
CREATE FUNCTION app_user_visible(user_id bigint) RETURNS boolean
    LANGUAGE plpgsql STABLE
    AS $$
BEGIN
    IF nullif(current_setting('app.company_id', true), '') IS NULL THEN
        RETURN true;
    END IF;
    RETURN EXISTS (
        SELECT 1 FROM memberships m
        WHERE m.user_id = app_user_visible.user_id AND m.company_id = app_company_id());
END
$$;

ALTER TABLE users ENABLE ROW LEVEL SECURITY;
ALTER TABLE users FORCE ROW LEVEL SECURITY;

CREATE POLICY users_by_company ON users TO recordant_app
    USING (app_user_visible(id))
    WITH CHECK (app_user_visible(id));
