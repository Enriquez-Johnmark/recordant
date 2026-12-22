-- Company settings and user admin (W7.1, D-165): deactivating a person,
-- roles a company makes its own, and its idle time.

-- 1. Deactivating is a mark on the membership, never a delete: a grant to
--    the person, their private filters and their name on what they did all
--    hang on that row (0022, 0033, 0007), and reactivating gives them back.
ALTER TABLE memberships
    ADD COLUMN deactivated_at timestamptz,
    ADD COLUMN deactivated_by bigint REFERENCES users (id),
    ADD CONSTRAINT memberships_deactivated_by_someone
        CHECK ((deactivated_at IS NULL) = (deactivated_by IS NULL));

--    The lookups before any company is set leave a deactivated membership
--    out, so the person's next request no longer finds the company.
GRANT SELECT (deactivated_at) ON memberships TO recordant_lookup;
GRANT CREATE ON SCHEMA public TO recordant_lookup;
SET LOCAL ROLE recordant_lookup;
CREATE OR REPLACE FUNCTION user_company_ids(p_user_id bigint) RETURNS TABLE (company_id varchar(26))
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT m.company_id
    FROM memberships m
    JOIN companies c ON c.id = m.company_id
    WHERE m.user_id = p_user_id AND m.deactivated_at IS NULL AND c.status = 'active'
    ORDER BY m.last_used_at DESC NULLS LAST, m.company_id
$$;
CREATE OR REPLACE FUNCTION user_companies(p_user_id bigint) RETURNS TABLE (company_id varchar(26), name text)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT c.id, c.name
    FROM memberships m
    JOIN companies c ON c.id = m.company_id
    WHERE m.user_id = p_user_id AND m.deactivated_at IS NULL AND c.status = 'active'
    ORDER BY lower(c.name), c.id
$$;
CREATE OR REPLACE FUNCTION user_is_suspended(p_user_id bigint) RETURNS boolean
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = p_user_id AND m.deactivated_at IS NULL)
       AND NOT EXISTS (
           SELECT 1 FROM memberships m JOIN companies c ON c.id = m.company_id
           WHERE m.user_id = p_user_id AND m.deactivated_at IS NULL AND c.status = 'active')
$$;
--    Tells sign-in why someone deactivated everywhere has no company.
CREATE FUNCTION user_is_deactivated(p_user_id bigint) RETURNS boolean
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = p_user_id)
       AND NOT EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = p_user_id AND m.deactivated_at IS NULL)
$$;
REVOKE ALL ON FUNCTION user_is_deactivated(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION user_is_deactivated(bigint) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

--    The console counts the people who can work in a company.
GRANT SELECT (deactivated_at) ON memberships TO recordant_console;
GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;
CREATE OR REPLACE FUNCTION console_companies()
    RETURNS TABLE (id varchar(26), name text, legal_name text, tin text, status text,
                   suspended_at timestamptz, created_at timestamptz,
                   members bigint, stored_bytes bigint)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT c.id, c.name, c.legal_name, c.tin, c.status, c.suspended_at, c.created_at,
           (SELECT count(*) FROM memberships m WHERE m.company_id = c.id AND m.deactivated_at IS NULL),
           (SELECT coalesce(sum(o.size_bytes), 0)::bigint FROM original_files o WHERE o.company_id = c.id)
    FROM companies c
    ORDER BY lower(c.name), c.id
$$;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;

--    A deactivated person has no way into any Folder, whatever their role
--    and their own grants say. The rest is as in 0029.
CREATE OR REPLACE FUNCTION folder_access_paths(p_user bigint)
    RETURNS TABLE (folder_id varchar(26), via text, list_id varchar(26), role_id varchar(26),
                   level_rank smallint)
    LANGUAGE sql STABLE
    AS $$
    SELECT p.folder_id, p.via, p.list_id, p.role_id, p.level_rank
    FROM memberships m
    JOIN folder_role_paths() p ON p.company_id = m.company_id AND p.role_id = m.role_id
    WHERE m.user_id = p_user AND m.deactivated_at IS NULL
    UNION ALL
    SELECT f.id, 'person', g.folder_id, NULL,
           (CASE g.level WHEN 'view' THEN 1 WHEN 'contribute' THEN 2 ELSE 3 END)::smallint
    FROM memberships m
    JOIN folder_grants g ON g.company_id = m.company_id AND g.user_id = m.user_id
    JOIN folders f ON f.company_id = g.company_id AND f.acl_folder_id = g.folder_id
    WHERE m.user_id = p_user AND m.deactivated_at IS NULL
$$;

-- 2. Which roles are the presets: a company may rename Staff and Viewer, so
--    a name no longer says. No page could rename one until now.
ALTER TABLE roles
    ADD COLUMN preset text CHECK (preset IN ('admin', 'staff', 'viewer'));
ALTER TABLE roles NO FORCE ROW LEVEL SECURITY;
UPDATE roles SET preset = lower(name) WHERE name IN ('Admin', 'Staff', 'Viewer');
ALTER TABLE roles FORCE ROW LEVEL SECURITY;
CREATE UNIQUE INDEX roles_one_of_each_preset ON roles (company_id, preset) WHERE preset IS NOT NULL;

CREATE OR REPLACE FUNCTION add_presets(p_company varchar(26)) RETURNS void
    LANGUAGE plpgsql VOLATILE
    AS $$
DECLARE
    staff varchar(26) := new_ulid();
    viewer varchar(26) := new_ulid();
    general varchar(26) := new_ulid();
BEGIN
    INSERT INTO roles (company_id, id, name, abilities, preset) VALUES
        (p_company, new_ulid(), 'Admin', ARRAY['use', 'download', 'export', 'admin', 'inbox_review'], 'admin'),
        (p_company, staff, 'Staff', ARRAY['use', 'download'], 'staff'),
        (p_company, viewer, 'Viewer', ARRAY['use'], 'viewer');
    INSERT INTO folders (company_id, id, name) VALUES (p_company, general, 'General');
    INSERT INTO folder_grants (company_id, id, folder_id, role_id, level) VALUES
        (p_company, new_ulid(), general, staff, 'contribute'),
        (p_company, new_ulid(), general, viewer, 'view');
    PERFORM add_document_type_presets(p_company);
END
$$;
GRANT INSERT (preset) ON roles TO recordant_console;

--    Admin always means the same, and the presets stay (D-165). The app
--    never says which role is a preset.
CREATE FUNCTION keep_the_preset_roles() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.preset IS NOT NULL THEN
            RAISE EXCEPTION 'a preset role is never deleted' USING ERRCODE = 'check_violation';
        END IF;
        RETURN OLD;
    END IF;
    IF NEW.preset IS DISTINCT FROM OLD.preset THEN
        RAISE EXCEPTION 'which role is a preset never changes' USING ERRCODE = 'check_violation';
    END IF;
    IF OLD.preset = 'admin' AND (NEW.name <> OLD.name OR NEW.abilities <> OLD.abilities) THEN
        RAISE EXCEPTION 'the Admin role never changes' USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER roles_keep_the_presets
    BEFORE UPDATE OR DELETE ON roles
    FOR EACH ROW EXECUTE FUNCTION keep_the_preset_roles();
REVOKE ALL ON FUNCTION keep_the_preset_roles() FROM PUBLIC;
REVOKE INSERT, UPDATE ON roles FROM recordant_app;
GRANT INSERT (company_id, id, name, abilities), UPDATE (name, abilities, updated_at) ON roles TO recordant_app;

-- 3. A role goes when nobody has it. An ended invitation lets go of it (the
--    log has the name); an open one holds on to it.
ALTER TABLE invitations
    ALTER COLUMN role_id DROP NOT NULL,
    DROP CONSTRAINT invitations_company_id_role_id_fkey,
    ADD CONSTRAINT invitations_role_fkey FOREIGN KEY (company_id, role_id)
        REFERENCES roles (company_id, id) ON DELETE SET NULL (role_id),
    ADD CONSTRAINT invitations_open_ones_have_a_role
        CHECK (role_id IS NOT NULL OR accepted_at IS NOT NULL OR cancelled_at IS NOT NULL);

-- 4. An admin sets the idle time (0010) and nothing else of the company's
--    record, which our staff keep.
GRANT UPDATE (idle_minutes, updated_at) ON companies TO recordant_app;
