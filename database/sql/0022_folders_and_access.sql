-- Folders and access levels (W2.7, D-151, ADR 0006). Folders alone decide
-- who may open a Document. A grant gives a role or one person View,
-- Contribute or Manage on a Folder; each level includes the one before it.
-- Subfolders follow the Folder above them unless marked Restricted, so
-- grants sit only on top-level and Restricted folders, and every Folder
-- names the Folder whose grants apply to it (acl_folder_id). The check is
-- then one join (folder_access below).

-- 1. Folders. The database keeps acl_folder_id: whatever a writer sets, a
--    top-level or Restricted folder is its own, and any other follows its
--    parent's (section 3).
CREATE TABLE folders (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    parent_id varchar(26),
    name text NOT NULL CHECK (name = btrim(name) AND length(name) BETWEEN 1 AND 120),
    restricted boolean NOT NULL DEFAULT false,
    acl_folder_id varchar(26) NOT NULL,
    created_by bigint REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT folders_not_inside_themselves CHECK (parent_id IS DISTINCT FROM id),
    CONSTRAINT folders_own_list_only_at_the_top_or_restricted
        CHECK ((acl_folder_id = id) = (parent_id IS NULL OR restricted)),
    -- What a grant points at: a Folder that is its own list (section 2).
    CONSTRAINT folders_with_their_list UNIQUE (company_id, id, acl_folder_id),
    FOREIGN KEY (company_id, parent_id) REFERENCES folders (company_id, id),
    FOREIGN KEY (company_id, acl_folder_id) REFERENCES folders (company_id, id)
);
-- Two Folders side by side never share a name, whatever the capitals.
CREATE UNIQUE INDEX folders_one_name_per_parent
    ON folders (company_id, coalesce(parent_id, ''), lower(name));
CREATE INDEX folders_parent_index ON folders (company_id, parent_id);
CREATE INDEX folders_acl_index ON folders (company_id, acl_folder_id);

-- 2. Grants: one Folder, exactly one role or one person, one level. The
--    reference to the Folder includes its acl_folder_id, always the Folder
--    itself here, so a grant can sit only on a Folder that is its own list,
--    and a Folder with grants cannot stop being one until they are removed.
--    A person's grant names their membership, so it is always someone of the
--    same company; it goes when they leave, as a role's goes with the role.
CREATE TABLE folder_grants (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    folder_id varchar(26) NOT NULL,
    acl_folder_id varchar(26) GENERATED ALWAYS AS (folder_id) STORED,
    role_id varchar(26),
    user_id bigint,
    level text NOT NULL CHECK (level IN ('view', 'contribute', 'manage')),
    created_by bigint REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT folder_grants_one_grantee CHECK ((role_id IS NULL) <> (user_id IS NULL)),
    CONSTRAINT folder_grants_only_on_their_own_list
        FOREIGN KEY (company_id, folder_id, acl_folder_id)
        REFERENCES folders (company_id, id, acl_folder_id) ON DELETE CASCADE,
    FOREIGN KEY (company_id, role_id) REFERENCES roles (company_id, id) ON DELETE CASCADE,
    FOREIGN KEY (company_id, user_id) REFERENCES memberships (company_id, user_id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX folder_grants_one_per_role
    ON folder_grants (company_id, folder_id, role_id) WHERE role_id IS NOT NULL;
CREATE UNIQUE INDEX folder_grants_one_per_person
    ON folder_grants (company_id, folder_id, user_id) WHERE user_id IS NOT NULL;
CREATE INDEX folder_grants_role_index ON folder_grants (company_id, role_id);
CREATE INDEX folder_grants_person_index ON folder_grants (company_id, user_id);

-- 3. Where a Folder sits. Before a Folder is written: it keeps its id; a
--    move never puts it inside itself (moves in one company take turns, so
--    two moves cannot make a loop together); and its acl_folder_id is set.
CREATE FUNCTION place_the_folder() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    above varchar(26);
BEGIN
    IF TG_OP = 'UPDATE' AND (NEW.id <> OLD.id OR NEW.company_id <> OLD.company_id) THEN
        RAISE EXCEPTION 'a Folder keeps its id' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF TG_OP = 'UPDATE' AND NEW.parent_id IS DISTINCT FROM OLD.parent_id THEN
        PERFORM pg_advisory_xact_lock(hashtextextended('recordant.folders:' || NEW.company_id, 0));
        IF EXISTS (
            WITH RECURSIVE up(id, parent_id) AS (
                SELECT f.id, f.parent_id FROM folders f
                WHERE f.company_id = NEW.company_id AND f.id = NEW.parent_id
                UNION
                SELECT f.id, f.parent_id FROM folders f
                JOIN up ON f.company_id = NEW.company_id AND f.id = up.parent_id
            )
            SELECT 1 FROM up WHERE up.id = NEW.id
        ) THEN
            RAISE EXCEPTION 'a Folder cannot go inside itself'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
    END IF;
    IF NEW.parent_id IS NULL OR NEW.restricted THEN
        NEW.acl_folder_id := NEW.id;
    ELSE
        SELECT p.acl_folder_id INTO above
        FROM folders p
        WHERE p.company_id = NEW.company_id AND p.id = NEW.parent_id;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'no Folder % in this company', NEW.parent_id
                USING ERRCODE = 'foreign_key_violation';
        END IF;
        NEW.acl_folder_id := above;
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER folders_are_placed
    BEFORE INSERT OR UPDATE ON folders
    FOR EACH ROW EXECUTE FUNCTION place_the_folder();

-- After a Folder's list changes, the subfolders that follow it follow the
-- new one, and theirs in turn.
CREATE FUNCTION follow_the_folder_above() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.acl_folder_id IS DISTINCT FROM OLD.acl_folder_id THEN
        UPDATE folders f
        SET acl_folder_id = NEW.acl_folder_id
        WHERE f.company_id = NEW.company_id AND f.parent_id = NEW.id AND NOT f.restricted;
    END IF;
    RETURN NULL;
END
$$;

CREATE TRIGGER subfolders_follow
    AFTER UPDATE ON folders
    FOR EACH ROW EXECUTE FUNCTION follow_the_folder_above();

-- 4. Each Document lives in one Folder once it is filed; in the Inbox it has
--    none yet (D-092 decides who sees it there).
ALTER TABLE documents ADD COLUMN folder_id varchar(26);
ALTER TABLE documents
    ADD CONSTRAINT documents_folder_fkey FOREIGN KEY (company_id, folder_id) REFERENCES folders (company_id, id);
CREATE INDEX documents_folder_index ON documents (company_id, folder_id);

-- 5. What a person may do in each Folder of the current company: 1 View,
--    2 Contribute, 3 Manage. A role with `admin` manages every Folder
--    (Confidential folders come with W2.8); anyone else holds the highest of
--    their own grant and their role's on the Folder's list. Runs as the
--    caller, so row-level security keeps it to the company set by the guard,
--    and with no company it fails like any company query.
CREATE FUNCTION folder_access(p_user bigint)
    RETURNS TABLE (folder_id varchar(26), level_rank smallint)
    LANGUAGE sql STABLE
    AS $$
    WITH me AS (
        SELECT m.role_id, 'admin' = ANY (r.abilities) AS admin
        FROM memberships m
        JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
        WHERE m.user_id = p_user
    ),
    granted AS (
        SELECT g.folder_id,
               max(CASE g.level WHEN 'view' THEN 1 WHEN 'contribute' THEN 2 ELSE 3 END) AS level_rank
        FROM folder_grants g
        CROSS JOIN me
        WHERE g.user_id = p_user OR g.role_id = me.role_id
        GROUP BY g.folder_id
    )
    SELECT f.id, (CASE WHEN me.admin THEN 3 ELSE g.level_rank END)::smallint
    FROM me
    CROSS JOIN folders f
    LEFT JOIN granted g ON g.folder_id = f.acl_folder_id
    WHERE me.admin OR g.level_rank IS NOT NULL
$$;

REVOKE ALL ON FUNCTION place_the_folder(), follow_the_folder_above(), folder_access(bigint)
    FROM PUBLIC;
GRANT EXECUTE ON FUNCTION folder_access(bigint) TO recordant_app;

-- 6. Each company sees only its own rows.
ALTER TABLE folders ENABLE ROW LEVEL SECURITY;
ALTER TABLE folders FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON folders TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
ALTER TABLE folder_grants ENABLE ROW LEVEL SECURITY;
ALTER TABLE folder_grants FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON folder_grants TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT, INSERT, UPDATE, DELETE ON folders, folder_grants TO recordant_app;
GRANT SELECT, DELETE ON folders, folder_grants TO recordant_purge;

-- 7. A company starts with its preset roles (0008) and a General Folder that
--    Staff contribute to and Viewers view; admins manage it like every
--    Folder. The staff console makes new companies this way; it may add
--    these rows, never read them.
CREATE FUNCTION add_presets(p_company varchar(26)) RETURNS void
    LANGUAGE plpgsql VOLATILE
    AS $$
DECLARE
    staff varchar(26) := new_ulid();
    viewer varchar(26) := new_ulid();
    general varchar(26) := new_ulid();
BEGIN
    INSERT INTO roles (company_id, id, name, abilities) VALUES
        (p_company, new_ulid(), 'Admin', ARRAY['use', 'download', 'export', 'admin', 'inbox_review']),
        (p_company, staff, 'Staff', ARRAY['use', 'download']),
        (p_company, viewer, 'Viewer', ARRAY['use']);
    INSERT INTO folders (company_id, id, name) VALUES (p_company, general, 'General');
    INSERT INTO folder_grants (company_id, id, folder_id, role_id, level) VALUES
        (p_company, new_ulid(), general, staff, 'contribute'),
        (p_company, new_ulid(), general, viewer, 'view');
END
$$;
REVOKE ALL ON FUNCTION add_presets(varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION add_presets(varchar) TO recordant_console;

GRANT INSERT (company_id, id, name) ON folders TO recordant_console;
CREATE POLICY console_presets ON folders
    FOR INSERT TO recordant_console
    WITH CHECK (true);
GRANT INSERT (company_id, id, folder_id, role_id, level) ON folder_grants TO recordant_console;
CREATE POLICY console_presets ON folder_grants
    FOR INSERT TO recordant_console
    WITH CHECK (true);

-- The console's function belongs to its role (0009), which alone may
-- replace it.
GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;

CREATE OR REPLACE FUNCTION console_create_company(p_id varchar(26), p_name text, p_legal_name text, p_tin text, p_slug text)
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
    PERFORM add_presets(p_id);
    RETURN true;
END
$$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;

-- One way to start a company: the roles alone are no longer enough.
DROP FUNCTION add_preset_roles(varchar);

-- 8. Existing companies. Forced row-level security hides company rows from
--    the schema owner who runs migrations, so lift the forcing for this
--    transaction only and put it back below (as 0008 did).
ALTER TABLE companies NO FORCE ROW LEVEL SECURITY;
ALTER TABLE roles NO FORCE ROW LEVEL SECURITY;
ALTER TABLE documents NO FORCE ROW LEVEL SECURITY;
ALTER TABLE folders NO FORCE ROW LEVEL SECURITY;
ALTER TABLE folder_grants NO FORCE ROW LEVEL SECURITY;

-- Every company gets its General Folder, with Staff and Viewer as for a new
-- one when it still has roles of those names.
INSERT INTO folders (company_id, id, name)
SELECT c.id, new_ulid(), 'General' FROM companies c;
INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
SELECT f.company_id, new_ulid(), f.id, r.id, CASE r.name WHEN 'Staff' THEN 'contribute' ELSE 'view' END
FROM folders f
JOIN roles r ON r.company_id = f.company_id AND r.name IN ('Staff', 'Viewer');

-- The spike's filing took the Folder as typed text (filed_to): each
-- distinct text (ignoring capitals) becomes a top-level Folder named as it
-- was first typed, and a filed Document with none goes to General.
INSERT INTO folders (company_id, id, name)
SELECT t.company_id, new_ulid(), t.name
FROM (
    SELECT DISTINCT ON (d.company_id, lower(btrim(left(btrim(d.filed_to), 120))))
           d.company_id, btrim(left(btrim(d.filed_to), 120)) AS name
    FROM documents d
    WHERE d.status <> 'inbox' AND btrim(coalesce(d.filed_to, '')) <> ''
    ORDER BY d.company_id, lower(btrim(left(btrim(d.filed_to), 120))), d.created_at, d.id
) t
WHERE lower(t.name) <> 'general';

UPDATE documents d
SET folder_id = f.id
FROM folders f
WHERE d.status <> 'inbox'
  AND f.company_id = d.company_id AND f.parent_id IS NULL
  AND lower(f.name) = lower(coalesce(nullif(btrim(left(btrim(coalesce(d.filed_to, '')), 120)), ''), 'General'));

ALTER TABLE companies FORCE ROW LEVEL SECURITY;
ALTER TABLE roles FORCE ROW LEVEL SECURITY;
ALTER TABLE documents FORCE ROW LEVEL SECURITY;
ALTER TABLE folders FORCE ROW LEVEL SECURITY;
ALTER TABLE folder_grants FORCE ROW LEVEL SECURITY;

-- A filed Document is always in a Folder; the typed text goes.
ALTER TABLE documents
    ADD CONSTRAINT documents_filed_in_a_folder CHECK (status = 'inbox' OR folder_id IS NOT NULL);
ALTER TABLE documents DROP COLUMN filed_to;
