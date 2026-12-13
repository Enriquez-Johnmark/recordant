-- Confidential folders (W2.8, D-152, D-055). A Folder with its own list (a
-- top-level or Restricted folder) can be marked Confidential, and then it
-- and everything inside it, Restricted subfolders included, is closed to
-- company admins who hold no grant there: the Manage that `admin` gives on
-- every Folder (0022) stops at Confidential folders.

-- 1. The mark, and what the database works out from it. `confidential` is
--    kept like acl_folder_id: whatever a writer sets, a Folder is
--    Confidential when it is marked or the Folder above it is (section 2).
ALTER TABLE folders
    ADD COLUMN marked_confidential boolean NOT NULL DEFAULT false,
    ADD COLUMN confidential boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT folders_confidential_only_with_their_own_list
        CHECK (NOT marked_confidential OR acl_folder_id = id),
    ADD CONSTRAINT folders_marked_are_confidential
        CHECK (confidential OR NOT marked_confidential);

-- 2. Where a Folder sits, as in 0022, now also working out whether it is
--    Confidential from its own mark and the Folder above it.
CREATE OR REPLACE FUNCTION place_the_folder() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    above varchar(26);
    above_confidential boolean := false;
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
    IF NEW.parent_id IS NOT NULL THEN
        SELECT p.acl_folder_id, p.confidential INTO above, above_confidential
        FROM folders p
        WHERE p.company_id = NEW.company_id AND p.id = NEW.parent_id;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'no Folder % in this company', NEW.parent_id
                USING ERRCODE = 'foreign_key_violation';
        END IF;
    END IF;
    IF NEW.parent_id IS NULL OR NEW.restricted THEN
        NEW.acl_folder_id := NEW.id;
    ELSE
        NEW.acl_folder_id := above;
    END IF;
    NEW.confidential := NEW.marked_confidential OR above_confidential;
    RETURN NEW;
END
$$;

-- After a Folder becomes Confidential or stops being so, every Folder
-- inside it follows, Restricted or not, and theirs in turn.
CREATE FUNCTION follow_the_confidential_mark() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.confidential IS DISTINCT FROM OLD.confidential THEN
        UPDATE folders f
        SET confidential = NEW.confidential OR f.marked_confidential
        WHERE f.company_id = NEW.company_id AND f.parent_id = NEW.id;
    END IF;
    RETURN NULL;
END
$$;

CREATE TRIGGER subfolders_follow_the_confidential_mark
    AFTER UPDATE ON folders
    FOR EACH ROW EXECUTE FUNCTION follow_the_confidential_mark();

-- 3. A Folder marked Confidential keeps someone besides the admins who can
--    manage it: Manage given to a person, or to a role without `admin`.
--    (It runs after folders_are_placed, by name, so acl_folder_id is set; a
--    Folder without its own list is refused by the check in section 1.)
CREATE FUNCTION check_the_confidential_mark() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    -- Nested, so a Folder written unmarked never reads the grants: the
    -- staff console adds the General Folder (0022) and may not read them.
    IF NEW.marked_confidential
       AND (TG_OP = 'INSERT' OR NOT OLD.marked_confidential)
       AND NEW.acl_folder_id = NEW.id THEN
        IF NOT EXISTS (
            SELECT 1
            FROM folder_grants g
            LEFT JOIN roles r ON r.company_id = g.company_id AND r.id = g.role_id
            WHERE g.company_id = NEW.company_id
              AND g.folder_id = NEW.id
              AND g.level = 'manage'
              AND (g.user_id IS NOT NULL OR NOT ('admin' = ANY (r.abilities)))
        ) THEN
            RAISE EXCEPTION 'a Confidential folder needs someone besides the admins to manage it'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER folders_confidential_keep_a_manager
    BEFORE INSERT OR UPDATE ON folders
    FOR EACH ROW EXECUTE FUNCTION check_the_confidential_mark();

-- 4. What a person may do in each Folder, as in 0022, except that `admin`
--    no longer manages a Confidential folder: there an admin holds only
--    what their own grant or their role's gives.
CREATE OR REPLACE FUNCTION folder_access(p_user bigint)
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
    SELECT f.id, (CASE WHEN me.admin AND NOT f.confidential THEN 3 ELSE g.level_rank END)::smallint
    FROM me
    CROSS JOIN folders f
    LEFT JOIN granted g ON g.folder_id = f.acl_folder_id
    WHERE (me.admin AND NOT f.confidential) OR g.level_rank IS NOT NULL
$$;

REVOKE ALL ON FUNCTION follow_the_confidential_mark(), check_the_confidential_mark() FROM PUBLIC;
