-- Companies and our staff console (W1.1, F1.1, F1.13; D-095, D-124, D-139).
--
-- Our staff create, suspend and reactivate companies and see how much each
-- uses. They never see document content (D-095). The console works through
-- three functions owned by a new role, recordant_console, which may read a
-- company's own record, count its members and add up its file sizes, and
-- nothing else: no document title, file name, storage key or text. So even a
-- bug in the console cannot show document content; the database refuses.

-- 1. What a company is: its names, its tax number and whether it is active.
--    A suspended company keeps all its data; its people cannot sign in.
ALTER TABLE companies
    ADD CONSTRAINT companies_name_check CHECK (name = btrim(name) AND length(name) BETWEEN 1 AND 200),
    ADD COLUMN legal_name text
        CONSTRAINT companies_legal_name_check CHECK (legal_name = btrim(legal_name) AND length(legal_name) BETWEEN 1 AND 200),
    -- BIR tax identification number, digits only: 9 digits, then a 3- or
    -- 5-digit branch code (000 or 00000 for the head office).
    ADD COLUMN tin text
        CONSTRAINT companies_tin_check CHECK (tin ~ '^[0-9]{9}([0-9]{3}([0-9]{2})?)?$'),
    ADD COLUMN status text NOT NULL DEFAULT 'active'
        CONSTRAINT companies_status_check CHECK (status IN ('active', 'suspended')),
    ADD COLUMN suspended_at timestamptz,
    ADD COLUMN updated_at timestamptz NOT NULL DEFAULT now(),
    ADD CONSTRAINT companies_suspended_at_check CHECK ((status = 'suspended') = (suspended_at IS NOT NULL));

-- 2. Staff accounts (D-139). The framework has one session guard, so our
--    staff are people in `users` with this flag; only the `staff:create`
--    command sets it. A staff account is never a company member, and a
--    company member is never made staff: the triggers below refuse both, so
--    one account cannot be both our staff and a client's user.
ALTER TABLE users ADD COLUMN is_staff boolean NOT NULL DEFAULT false;

-- 3. The sign-in lookup role (0003) learns two more things, each a single
--    column: whether a company is active, and whether a person is staff.
GRANT SELECT (id, status) ON companies TO recordant_lookup;
CREATE POLICY company_status_lookup ON companies
    FOR SELECT TO recordant_lookup
    USING (true);
GRANT SELECT (id, is_staff) ON users TO recordant_lookup;
CREATE POLICY staff_lookup ON users
    FOR SELECT TO recordant_lookup
    USING (true);

-- 4. Sign-in finds only active companies, so a suspension takes effect on the
--    next request of everyone signed in; user_is_suspended() tells sign-in
--    why a person has none. The lookup role owns user_company_ids(), so it
--    replaces it; the new functions are handed to it as in 0003.
GRANT CREATE ON SCHEMA public TO recordant_lookup;
SET LOCAL ROLE recordant_lookup;
CREATE OR REPLACE FUNCTION user_company_ids(p_user_id bigint) RETURNS TABLE (company_id varchar(26))
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT m.company_id
    FROM memberships m
    JOIN companies c ON c.id = m.company_id
    WHERE m.user_id = p_user_id AND c.status = 'active'
    ORDER BY m.company_id
$$;
RESET ROLE;

CREATE FUNCTION user_is_suspended(p_user_id bigint) RETURNS boolean
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = p_user_id)
       AND NOT EXISTS (
           SELECT 1 FROM memberships m JOIN companies c ON c.id = m.company_id
           WHERE m.user_id = p_user_id AND c.status = 'active')
$$;
REVOKE ALL ON FUNCTION user_is_suspended(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION user_is_suspended(bigint) TO recordant_app;

CREATE FUNCTION refuse_staff_membership() RETURNS trigger
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM users u WHERE u.id = NEW.user_id AND u.is_staff) THEN
        RAISE EXCEPTION 'a staff account cannot belong to a company'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER memberships_not_for_staff
    BEFORE INSERT OR UPDATE OF user_id ON memberships
    FOR EACH ROW EXECUTE FUNCTION refuse_staff_membership();

CREATE FUNCTION refuse_staff_for_members() RETURNS trigger
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = NEW.id) THEN
        RAISE EXCEPTION 'a company member cannot be made staff'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER users_staff_are_not_members
    BEFORE INSERT OR UPDATE OF is_staff ON users
    FOR EACH ROW WHEN (NEW.is_staff) EXECUTE FUNCTION refuse_staff_for_members();
REVOKE ALL ON FUNCTION refuse_staff_membership(), refuse_staff_for_members() FROM PUBLIC;

ALTER FUNCTION user_is_suspended(bigint) OWNER TO recordant_lookup;
ALTER FUNCTION refuse_staff_membership() OWNER TO recordant_lookup;
ALTER FUNCTION refuse_staff_for_members() OWNER TO recordant_lookup;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

-- 5. The console role, made like the lookup role in 0003: no login, no
--    special powers, and the migrating user may switch to it but does not
--    inherit its rights.
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'recordant_console') THEN
        BEGIN
            CREATE ROLE recordant_console NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE;
        EXCEPTION
            WHEN unique_violation OR duplicate_object THEN
                NULL; -- another database on this server created it at the same moment
            WHEN insufficient_privilege THEN
                RAISE EXCEPTION 'role recordant_console does not exist, and % cannot create it', current_user
                    USING HINT = 'A database administrator must run database/provision.sql first.';
        END;
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_roles
        WHERE rolname = 'recordant_console' AND (rolsuper OR rolbypassrls OR rolcanlogin)
    ) THEN
        RAISE EXCEPTION 'role recordant_console exists with SUPERUSER, BYPASSRLS or LOGIN; refusing to continue';
    END IF;
    IF NOT (SELECT rolsuper FROM pg_roles WHERE rolname = current_user)
       AND NOT pg_has_role(current_user, 'recordant_console', 'SET') THEN
        BEGIN
            EXECUTE format('GRANT recordant_console TO %I WITH INHERIT FALSE, SET TRUE', current_user);
        EXCEPTION WHEN insufficient_privilege THEN
            RAISE EXCEPTION 'role recordant_console was created by another user, so % cannot take it on', current_user
                USING HINT = format('A database administrator must run once: GRANT recordant_console TO %I WITH INHERIT FALSE, SET TRUE', current_user);
        END;
    END IF;
END
$$;

-- What the console role may touch, column by column. No column of documents,
-- uploads, the log or users, and of document_versions only the size.
GRANT USAGE ON SCHEMA public TO recordant_console;
GRANT SELECT (id, name, legal_name, tin, slug, status, suspended_at, created_at),
      INSERT (id, name, legal_name, tin, slug),
      UPDATE (status, suspended_at, updated_at)
    ON companies TO recordant_console;
CREATE POLICY console ON companies TO recordant_console
    USING (true) WITH CHECK (true);
GRANT SELECT (company_id) ON memberships TO recordant_console;
CREATE POLICY console_counts ON memberships
    FOR SELECT TO recordant_console
    USING (true);
GRANT SELECT (company_id, size_bytes) ON document_versions TO recordant_console;
CREATE POLICY console_counts ON document_versions
    FOR SELECT TO recordant_console
    USING (true);
-- A new company gets the preset roles (0008).
GRANT INSERT (company_id, id, name, abilities) ON roles TO recordant_console;
CREATE POLICY console_presets ON roles
    FOR INSERT TO recordant_console
    WITH CHECK (true);
GRANT EXECUTE ON FUNCTION add_preset_roles(varchar), new_ulid() TO recordant_console;

-- 6. The console's three functions. The web app may run them; only the
--    console's handlers do (Semgrep: recordant.console-functions-only-in-the-console).
CREATE FUNCTION console_companies()
    RETURNS TABLE (id varchar(26), name text, legal_name text, tin text, status text,
                   suspended_at timestamptz, created_at timestamptz,
                   members bigint, stored_bytes bigint)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT c.id, c.name, c.legal_name, c.tin, c.status, c.suspended_at, c.created_at,
           (SELECT count(*) FROM memberships m WHERE m.company_id = c.id),
           (SELECT coalesce(sum(v.size_bytes), 0)::bigint FROM document_versions v WHERE v.company_id = c.id)
    FROM companies c
    ORDER BY lower(c.name), c.id
$$;

-- Creates the company with its preset roles. False when the slug is taken.
CREATE FUNCTION console_create_company(p_id varchar(26), p_name text, p_legal_name text, p_tin text, p_slug text)
    RETURNS boolean
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    INSERT INTO companies (id, name, legal_name, tin, slug)
    VALUES (p_id, p_name, p_legal_name, p_tin, p_slug)
    ON CONFLICT (slug) DO NOTHING;
    IF NOT FOUND THEN
        RETURN false;
    END IF;
    PERFORM add_preset_roles(p_id);
    RETURN true;
END
$$;

-- Suspends or reactivates. False when there is no such company.
CREATE FUNCTION console_set_company_status(p_id varchar(26), p_status text) RETURNS boolean
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    UPDATE companies c
    SET status = p_status,
        suspended_at = CASE WHEN p_status = 'suspended' THEN coalesce(c.suspended_at, now()) END,
        updated_at = now()
    WHERE c.id = p_id;
    RETURN FOUND;
END
$$;

REVOKE ALL ON FUNCTION console_companies(), console_create_company(varchar, text, text, text, text),
    console_set_company_status(varchar, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION console_companies(), console_create_company(varchar, text, text, text, text),
    console_set_company_status(varchar, text) TO recordant_app;

GRANT CREATE ON SCHEMA public TO recordant_console;
ALTER FUNCTION console_companies() OWNER TO recordant_console;
ALTER FUNCTION console_create_company(varchar, text, text, text, text) OWNER TO recordant_console;
ALTER FUNCTION console_set_company_status(varchar, text) OWNER TO recordant_console;
REVOKE CREATE ON SCHEMA public FROM recordant_console;
