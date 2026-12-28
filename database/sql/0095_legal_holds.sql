-- Legal hold (W11.2, D-073, D-235): what a company puts on hold can be
-- deleted by nobody until an admin releases it.
-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. A hold, and what is on it: Documents, Folders with all that is in them,
--    and all that is linked to a Contact or a Project.
CREATE TABLE holds (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    name text NOT NULL CONSTRAINT holds_name_is_tidy CHECK (text_is_tidy(name, 120)),
    reason text NOT NULL CONSTRAINT holds_reason_is_tidy CHECK (text_is_tidy(reason, 1000)),
    placed_by bigint NOT NULL REFERENCES users (id),
    placed_at timestamptz NOT NULL DEFAULT now(),
    released_by bigint REFERENCES users (id),
    released_at timestamptz,
    release_reason text CONSTRAINT holds_release_reason_is_tidy CHECK (text_is_tidy(release_reason, 1000)),
    PRIMARY KEY (company_id, id),
    CONSTRAINT holds_say_who_released CHECK (
        (released_by IS NULL) = (released_at IS NULL) AND (released_by IS NULL) = (release_reason IS NULL))
);
CREATE UNIQUE INDEX holds_one_of_a_name ON holds (company_id, lower(name)) WHERE released_at IS NULL;

CREATE TABLE hold_items (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    hold_id varchar(26) NOT NULL,
    document_id varchar(26),
    folder_id varchar(26),
    contact_id varchar(26),
    project_id varchar(26),
    added_by bigint NOT NULL REFERENCES users (id),
    added_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT hold_items_are_one_thing CHECK (num_nonnulls(document_id, folder_id, contact_id, project_id) = 1),
    CONSTRAINT hold_items_hold FOREIGN KEY (company_id, hold_id) REFERENCES holds (company_id, id),
    -- What was on a hold that is over may be deleted.
    CONSTRAINT hold_items_document
        FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id) ON DELETE CASCADE,
    CONSTRAINT hold_items_folder
        FOREIGN KEY (company_id, folder_id) REFERENCES folders (company_id, id) ON DELETE CASCADE,
    CONSTRAINT hold_items_contact FOREIGN KEY (company_id, contact_id) REFERENCES contacts (company_id, id),
    CONSTRAINT hold_items_project FOREIGN KEY (company_id, project_id) REFERENCES projects (company_id, id)
);
CREATE UNIQUE INDEX hold_items_once ON hold_items
    (company_id, hold_id, coalesce(document_id, folder_id, contact_id, project_id));
CREATE INDEX hold_items_by_document ON hold_items (company_id, document_id) WHERE document_id IS NOT NULL;
CREATE INDEX hold_items_by_folder ON hold_items (company_id, folder_id) WHERE folder_id IS NOT NULL;
CREATE INDEX hold_items_by_contact ON hold_items (company_id, contact_id) WHERE contact_id IS NOT NULL;
CREATE INDEX hold_items_by_project ON hold_items (company_id, project_id) WHERE project_id IS NOT NULL;

-- 2. Every Document a hold has reached, until it is released: one that leaves
--    the Folder, or loses its Link, stays on hold.
CREATE TABLE held_documents (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    document_id varchar(26) NOT NULL,
    hold_id varchar(26) NOT NULL,
    since timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, document_id, hold_id),
    CONSTRAINT held_documents_hold FOREIGN KEY (company_id, hold_id) REFERENCES holds (company_id, id),
    CONSTRAINT held_documents_document
        FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id) ON DELETE CASCADE
);
CREATE INDEX held_documents_by_hold ON held_documents (company_id, hold_id);

-- 3. The files the worker has locked in storage.
CREATE TABLE held_files (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    storage_key text NOT NULL,
    since timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, storage_key)
);

DO $$
DECLARE
    v_table text;
BEGIN
    FOREACH v_table IN ARRAY ARRAY['holds', 'hold_items', 'held_documents', 'held_files'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', v_table);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', v_table);
        EXECUTE format('CREATE POLICY company_isolation ON %I TO recordant_app, recordant_worker, recordant_purge
            USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id())', v_table);
        EXECUTE format('GRANT SELECT, DELETE ON %I TO recordant_purge', v_table);
    END LOOP;
    -- What storage has locked is the worker's own record.
    FOREACH v_table IN ARRAY ARRAY['holds', 'hold_items', 'held_documents'] LOOP
        EXECUTE format('CREATE TRIGGER %I BEFORE INSERT OR UPDATE OR DELETE ON %I
            FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving()', v_table || '_read_only_while_leaving', v_table);
    END LOOP;
END
$$;
GRANT SELECT, INSERT (company_id, id, name, reason, placed_by), UPDATE (released_by, release_reason)
    ON holds TO recordant_app;
GRANT SELECT, INSERT (company_id, id, hold_id, document_id, folder_id, contact_id, project_id, added_by)
    ON hold_items TO recordant_app;
GRANT SELECT, INSERT (company_id, document_id, hold_id) ON held_documents TO recordant_app;
GRANT SELECT ON held_files TO recordant_app;
-- The worker files Documents too (0048), and locks the files.
GRANT SELECT (company_id, id, released_at) ON holds TO recordant_worker;
GRANT SELECT (company_id, hold_id, document_id, folder_id, contact_id, project_id) ON hold_items TO recordant_worker;
GRANT SELECT (company_id, document_id, hold_id), INSERT (company_id, document_id, hold_id)
    ON held_documents TO recordant_worker;
GRANT SELECT, INSERT (company_id, storage_key), DELETE ON held_files TO recordant_worker;

-- 4. A hold is placed by an admin, and released once. Nothing is taken off
--    one that lasts, or added to one that is over.
CREATE FUNCTION holds_in_order() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF OLD.released_at IS NOT NULL OR NEW.released_by IS NULL THEN
            RAISE EXCEPTION 'a legal hold is released once'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
        NEW.released_at := now();
    END IF;
    IF NOT EXISTS (SELECT 1 FROM memberships m
                   JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
                   WHERE m.company_id = NEW.company_id AND m.deactivated_at IS NULL AND 'admin' = ANY (r.abilities)
                     AND m.user_id = CASE TG_OP WHEN 'INSERT' THEN NEW.placed_by ELSE NEW.released_by END) THEN
        RAISE EXCEPTION 'only an admin places or releases a legal hold'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER holds_in_order BEFORE INSERT OR UPDATE ON holds
    FOR EACH ROW EXECUTE FUNCTION holds_in_order();

CREATE FUNCTION hold_is_in_force() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM holds h
                   WHERE h.company_id = NEW.company_id AND h.id = NEW.hold_id AND h.released_at IS NULL) THEN
        RAISE EXCEPTION 'nothing is added to a legal hold that is over'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;

-- What is put on hold is locked first, as a reference to it locks it too:
-- whoever files in that Folder or links to that Contact at this moment is
-- waited for, or waits and then sees the hold.
CREATE FUNCTION hold_waits_its_turn() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    PERFORM 1 FROM holds h WHERE h.company_id = NEW.company_id AND h.id = NEW.hold_id FOR UPDATE;
    PERFORM 1 FROM folders f
    WHERE f.company_id = NEW.company_id AND f.id IN (
        WITH RECURSIVE inside AS (
            SELECT NEW.folder_id AS id
            UNION
            SELECT i.id FROM inside JOIN folders i ON i.company_id = NEW.company_id AND i.parent_id = inside.id)
        SELECT inside.id FROM inside)
    ORDER BY f.id FOR UPDATE;
    PERFORM 1 FROM contacts c
    WHERE c.company_id = NEW.company_id AND (c.id = NEW.contact_id OR c.merged_into = NEW.contact_id
          OR c.id = (SELECT k.merged_into FROM contacts k WHERE k.company_id = NEW.company_id AND k.id = NEW.contact_id))
    ORDER BY c.id FOR UPDATE;
    PERFORM 1 FROM projects p
    WHERE p.company_id = NEW.company_id AND (p.id = NEW.project_id OR p.merged_into = NEW.project_id
          OR p.id = (SELECT k.merged_into FROM projects k WHERE k.company_id = NEW.company_id AND k.id = NEW.project_id))
    ORDER BY p.id FOR UPDATE;
    RETURN NEW;
END
$$;
CREATE TRIGGER hold_items_first_wait BEFORE INSERT ON hold_items
    FOR EACH ROW EXECUTE FUNCTION hold_waits_its_turn();
CREATE TRIGGER hold_items_hold_is_in_force BEFORE INSERT ON hold_items
    FOR EACH ROW EXECUTE FUNCTION hold_is_in_force();
CREATE TRIGGER held_documents_hold_is_in_force BEFORE INSERT ON held_documents
    FOR EACH ROW EXECUTE FUNCTION hold_is_in_force();

-- 5. What a hold reaches. A row locked here cannot be deleted before it is on
--    hold, and one that is being deleted is left out.
CREATE FUNCTION hold_reaches(p_company varchar(26), p_hold varchar(26)) RETURNS void
    LANGUAGE sql VOLATILE SECURITY INVOKER SET search_path = public
    AS $$
    WITH RECURSIVE items AS MATERIALIZED (
        SELECT i.document_id, i.folder_id, i.contact_id, i.project_id FROM hold_items i
        WHERE i.company_id = p_company AND i.hold_id = p_hold
    ), inside AS (
        SELECT i.folder_id AS id FROM items i WHERE i.folder_id IS NOT NULL
        UNION
        SELECT f.id FROM inside JOIN folders f ON f.company_id = p_company AND f.parent_id = inside.id
    ), of_contacts AS (
        -- With every duplicate that was merged with it (D-225).
        SELECT c.id FROM contacts c
        WHERE c.company_id = p_company AND coalesce(c.merged_into, c.id) IN (
            SELECT coalesce(k.merged_into, k.id) FROM items i
            JOIN contacts k ON k.company_id = p_company AND k.id = i.contact_id)
    ), of_projects AS (
        SELECT p.id FROM projects p
        WHERE p.company_id = p_company AND coalesce(p.merged_into, p.id) IN (
            SELECT coalesce(k.merged_into, k.id) FROM items i
            JOIN projects k ON k.company_id = p_company AND k.id = i.project_id)
    ), reached AS (
        SELECT i.document_id AS id FROM items i WHERE i.document_id IS NOT NULL
        UNION SELECT d.id FROM inside JOIN documents d ON d.company_id = p_company AND d.folder_id = inside.id
        UNION SELECT l.document_id FROM of_contacts c
              JOIN document_links l ON l.company_id = p_company AND l.contact_id = c.id
        UNION SELECT l.document_id FROM of_projects p
              JOIN document_links l ON l.company_id = p_company AND l.project_id = p.id
    ), there AS (
        SELECT d.id FROM documents d
        WHERE d.company_id = p_company AND d.id IN (SELECT r.id FROM reached r)
          AND NOT EXISTS (SELECT 1 FROM held_documents h
                          WHERE h.company_id = p_company AND h.document_id = d.id AND h.hold_id = p_hold)
        ORDER BY d.id
        FOR KEY SHARE
    )
    INSERT INTO held_documents (company_id, document_id, hold_id)
    SELECT p_company, t.id, p_hold FROM there t
    ON CONFLICT DO NOTHING
$$;

CREATE FUNCTION holds_reach() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF TG_TABLE_NAME = 'hold_items' THEN
        PERFORM hold_reaches(NEW.company_id, NEW.hold_id);
        RETURN NULL;
    END IF;
    -- A Folder moved, or two records were made one: any hold may reach further.
    PERFORM hold_reaches(h.company_id, h.id) FROM holds h
    WHERE h.company_id = NEW.company_id AND h.released_at IS NULL;
    RETURN NULL;
END
$$;
CREATE TRIGGER hold_items_reach AFTER INSERT ON hold_items
    FOR EACH ROW EXECUTE FUNCTION holds_reach();
CREATE TRIGGER folders_holds_reach AFTER UPDATE OF parent_id ON folders
    FOR EACH ROW WHEN (NEW.parent_id IS DISTINCT FROM OLD.parent_id) EXECUTE FUNCTION holds_reach();
CREATE TRIGGER contacts_holds_reach AFTER UPDATE OF merged_into ON contacts
    FOR EACH ROW WHEN (NEW.merged_into IS NOT NULL AND OLD.merged_into IS NULL) EXECUTE FUNCTION holds_reach();
CREATE TRIGGER projects_holds_reach AFTER UPDATE OF merged_into ON projects
    FOR EACH ROW WHEN (NEW.merged_into IS NOT NULL AND OLD.merged_into IS NULL) EXECUTE FUNCTION holds_reach();

-- One Document that is filed, moved or linked: only what is about it is looked
-- at, since this happens all day.
CREATE FUNCTION holds_reach_a_document() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    WITH RECURSIVE above AS (
        SELECT f.id, f.parent_id FROM folders f
        WHERE f.company_id = NEW.company_id AND f.id = NEW.folder_id
        UNION
        SELECT f.id, f.parent_id FROM above JOIN folders f ON f.company_id = NEW.company_id AND f.id = above.parent_id
    )
    INSERT INTO held_documents (company_id, document_id, hold_id)
    SELECT DISTINCT i.company_id, NEW.id, i.hold_id FROM hold_items i
    JOIN holds h ON h.company_id = i.company_id AND h.id = i.hold_id AND h.released_at IS NULL
    WHERE i.company_id = NEW.company_id AND i.folder_id IN (SELECT a.id FROM above a)
    ON CONFLICT DO NOTHING;
    RETURN NULL;
END
$$;
CREATE TRIGGER documents_holds_reach AFTER INSERT ON documents
    FOR EACH ROW WHEN (NEW.folder_id IS NOT NULL) EXECUTE FUNCTION holds_reach_a_document();
CREATE TRIGGER documents_holds_reach_moved AFTER UPDATE OF folder_id ON documents
    FOR EACH ROW WHEN (NEW.folder_id IS NOT NULL AND NEW.folder_id IS DISTINCT FROM OLD.folder_id)
    EXECUTE FUNCTION holds_reach_a_document();

CREATE FUNCTION holds_reach_a_link() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    INSERT INTO held_documents (company_id, document_id, hold_id)
    SELECT DISTINCT i.company_id, NEW.document_id, i.hold_id FROM hold_items i
    JOIN holds h ON h.company_id = i.company_id AND h.id = i.hold_id AND h.released_at IS NULL
    WHERE i.company_id = NEW.company_id
      AND (i.contact_id IN (SELECT c.id FROM contacts c
                            WHERE c.company_id = NEW.company_id AND coalesce(c.merged_into, c.id) IN (
                                SELECT coalesce(k.merged_into, k.id) FROM contacts k
                                WHERE k.company_id = NEW.company_id AND k.id = NEW.contact_id))
           OR i.project_id IN (SELECT p.id FROM projects p
                               WHERE p.company_id = NEW.company_id AND coalesce(p.merged_into, p.id) IN (
                                   SELECT coalesce(k.merged_into, k.id) FROM projects k
                                   WHERE k.company_id = NEW.company_id AND k.id = NEW.project_id)))
    ON CONFLICT DO NOTHING;
    RETURN NULL;
END
$$;
CREATE TRIGGER document_links_holds_reach AFTER INSERT ON document_links
    FOR EACH ROW EXECUTE FUNCTION holds_reach_a_link();

-- 6. Nobody deletes what is on hold: no Document, no Version of one, and none
--    of what erasing takes. Only a restore from backup does, of what was
--    deleted before (D-199): then it was on hold no more.
CREATE FUNCTION is_held(p_company varchar(26), p_documents varchar(26)[]) RETURNS boolean
    LANGUAGE sql STABLE SECURITY INVOKER SET search_path = public
    AS $$
    SELECT EXISTS (SELECT 1 FROM held_documents h
                   WHERE h.company_id = p_company AND h.document_id = ANY (p_documents))
       AND current_setting('app.restoring', true) IS DISTINCT FROM 'on'
$$;

CREATE FUNCTION refuse_what_is_held() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF is_held(OLD.company_id, ARRAY[CASE TG_TABLE_NAME WHEN 'versions' THEN to_jsonb(OLD) ->> 'document_id' ELSE OLD.id END]) THEN
        RAISE EXCEPTION 'a legal hold keeps this'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN OLD;
END
$$;
CREATE TRIGGER documents_refuse_what_is_held BEFORE DELETE ON documents
    FOR EACH ROW EXECUTE FUNCTION refuse_what_is_held();
CREATE TRIGGER versions_refuse_what_is_held BEFORE DELETE ON versions
    FOR EACH ROW EXECUTE FUNCTION refuse_what_is_held();

-- A Folder that is on hold itself stays too, so that a hold keeps saying what
-- it is about.
CREATE FUNCTION refuse_a_held_folder() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM hold_items i
               JOIN holds h ON h.company_id = i.company_id AND h.id = i.hold_id AND h.released_at IS NULL
               WHERE i.company_id = OLD.company_id AND i.folder_id = OLD.id) THEN
        RAISE EXCEPTION 'a legal hold keeps this'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN OLD;
END
$$;
CREATE TRIGGER folders_refuse_what_is_held BEFORE DELETE ON folders
    FOR EACH ROW EXECUTE FUNCTION refuse_a_held_folder();

REVOKE ALL ON FUNCTION holds_in_order(), hold_is_in_force(), hold_waits_its_turn(), refuse_a_held_folder(), hold_reaches(varchar, varchar), holds_reach(),
    holds_reach_a_document(), holds_reach_a_link(), is_held(varchar, varchar[]), refuse_what_is_held() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION hold_reaches(varchar, varchar) TO recordant_app;
GRANT EXECUTE ON FUNCTION is_held(varchar, varchar[]) TO recordant_app, recordant_purge;

-- 7. What only the database does: letting go of what was on a hold that is
--    released, and refusing to erase what is on one. The rest of both
--    functions below is as it was (0069, 0094).
GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;
CREATE FUNCTION let_go() RETURNS trigger
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    DELETE FROM held_documents h WHERE h.company_id = NEW.company_id AND h.hold_id = NEW.id;
    RETURN NULL;
END
$$;
REVOKE ALL ON FUNCTION let_go() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION let_go() TO SESSION_USER;

-- A Contact that is on hold itself, or whose duplicate is.
CREATE FUNCTION contact_is_held(p_contacts varchar(26)[]) RETURNS boolean
    LANGUAGE sql STABLE SECURITY INVOKER SET search_path = public
    AS $$
    SELECT EXISTS (
        SELECT 1 FROM hold_items i
        JOIN holds h ON h.company_id = i.company_id AND h.id = i.hold_id AND h.released_at IS NULL
        JOIN contacts k ON k.company_id = i.company_id AND k.id = i.contact_id
        JOIN contacts c ON c.company_id = i.company_id AND coalesce(c.merged_into, c.id) = coalesce(k.merged_into, k.id)
        WHERE i.company_id = app_company_id() AND c.id = ANY (p_contacts))
$$;

GRANT EXECUTE ON FUNCTION contact_is_held(varchar[]) TO recordant_app;

-- Which of these cannot be erased now: the Contact is on hold, or the
-- Document that an entry, a Fact or a comment is about.
CREATE FUNCTION erasure_is_held(p_kind text, p_items varchar(26)[]) RETURNS boolean
    LANGUAGE sql STABLE SECURITY INVOKER SET search_path = public
    AS $$
    SELECT current_setting('app.restoring', true) IS DISTINCT FROM 'on' AND CASE p_kind
        WHEN 'contact' THEN contact_is_held(p_items)
        WHEN 'comment' THEN EXISTS (
            SELECT 1 FROM comments c JOIN held_documents h ON h.company_id = c.company_id AND h.document_id = c.document_id
            WHERE c.company_id = app_company_id() AND c.id = ANY (p_items))
        WHEN 'fact' THEN EXISTS (
            SELECT 1 FROM fact_sources s
            JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
            JOIN held_documents h ON h.company_id = v.company_id AND h.document_id = v.document_id
            WHERE s.company_id = app_company_id() AND s.fact_id = ANY (p_items))
        WHEN 'entry' THEN EXISTS (
            SELECT 1 FROM activity_chain c JOIN held_documents h ON h.company_id = c.company_id AND h.document_id = c.document_id
            WHERE c.company_id = app_company_id() AND c.entry_id = ANY (p_items))
            OR contact_is_held(ARRAY(SELECT l.subject_id FROM activity_log l
                                     WHERE l.company_id = app_company_id() AND l.id = ANY (p_items) AND l.subject_type = 'contact'))
        ELSE false END
$$;
REVOKE ALL ON FUNCTION contact_is_held(varchar[]), erasure_is_held(text, varchar[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION erasure_is_held(text, varchar[]) TO recordant_app;
CREATE OR REPLACE FUNCTION erasure_is_kept(p_kind text, p_items varchar(26)[]) RETURNS void
    LANGUAGE plpgsql STABLE SET search_path = public
    AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM unnest(p_items) AS item (id)
               WHERE NOT EXISTS (SELECT 1 FROM deletions_due d
                                 WHERE d.company_id = app_company_id() AND d.kind = p_kind
                                   AND d.item_id = item.id AND d.category = 'erasure')) THEN
        RAISE EXCEPTION 'an erasure is kept outside the database too'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF erasure_is_held(p_kind, p_items) THEN
        RAISE EXCEPTION 'a legal hold keeps this'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
END
$$;
CREATE OR REPLACE FUNCTION delete_this_company() RETURNS void
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
DECLARE
    v_company varchar(26) := app_company_id();
    v_counts jsonb;
    v_table text;
    v_left boolean;
BEGIN
    -- A restore from backup may have taken the end of the contract back too.
    IF NOT EXISTS (SELECT 1 FROM companies c
                   WHERE c.id = v_company AND c.deleted_at IS NULL
                     AND (c.leaving_at <= now() - interval '30 days'
                          OR current_setting('app.restoring', true) = 'on')) THEN
        RAISE EXCEPTION 'a company is deleted 30 days after its contract ended, and no sooner'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    v_counts := jsonb_build_object(
        'documents', (SELECT count(*) FROM documents d WHERE d.company_id = v_company),
        'versions', (SELECT count(*) FROM versions v WHERE v.company_id = v_company),
        'contacts', (SELECT count(*) FROM contacts c WHERE c.company_id = v_company),
        'projects', (SELECT count(*) FROM projects p WHERE p.company_id = v_company),
        'people', (SELECT count(*) FROM memberships m WHERE m.company_id = v_company),
        'log_entries', (SELECT count(*) FROM activity_log l WHERE l.company_id = v_company));
    -- What points at others goes before them.
    FOREACH v_table IN ARRAY ARRAY[
        'support_access_folders', 'support_accesses', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
        'fact_sources', 'facts', 'record_checklists', 'checklist_types', 'checklists', 'document_links', 'document_relations', 'upload_attachments', 'import_files', 'imports', 'uploads', 'document_requests', 'derived_files', 'original_files',
        'version_states', 'approval_steps', 'approvals', 'versions', 'shared_files', 'documents', 'projects', 'contact_people', 'contacts',
        'link_types', 'sensitivity_folders', 'document_type_folders', 'document_type_fields', 'document_type_facts', 'document_type_steps', 'document_types',
        'folder_grants', 'folders', 'invitations', 'memberships', 'roles', 'pages_read', 'search_counts',
        'company_exports'
    ] LOOP
        EXECUTE format('DELETE FROM %I WHERE company_id = $1', v_table) USING v_company;
    END LOOP;
    -- A table made later and forgotten above stops all of this.
    FOR v_table IN
        SELECT c.relname FROM pg_class c
        JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'company_id' AND NOT a.attisdropped
        WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p')
          AND c.relname NOT IN ('security_log', 'deletions_due')
    LOOP
        EXECUTE format('SELECT EXISTS (SELECT 1 FROM %I WHERE company_id = $1)', v_table) INTO v_left USING v_company;
        IF v_left THEN
            RAISE EXCEPTION 'something of the company is left in %', v_table
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
    END LOOP;
    UPDATE companies c
    SET tin = NULL, slug = 'left-' || lower(c.id), status = 'suspended', suspended_at = now(), updated_at = now(),
        idle_minutes = NULL, sign_in_provider = NULL, sign_in_organisation = NULL, project_word = NULL, project_words = NULL,
        leaving_at = coalesce(c.leaving_at, now()), deleted_at = now(), deleted_counts = v_counts
    WHERE c.id = v_company;
END
$$;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;

CREATE TRIGGER holds_let_go AFTER UPDATE OF released_by ON holds
    FOR EACH ROW EXECUTE FUNCTION let_go();

-- 8. Which companies have files that are to be locked in storage, or no
--    longer are: the scheduler asks, and the worker does it.
GRANT SELECT (company_id, document_id) ON held_documents TO recordant_console;
GRANT SELECT (company_id, storage_key) ON held_files TO recordant_console;
GRANT SELECT (company_id, id, document_id) ON versions TO recordant_console;
GRANT SELECT (version_id) ON original_files TO recordant_console;
CREATE POLICY console_holds ON held_documents FOR SELECT TO recordant_console USING (true);
CREATE POLICY console_holds ON held_files FOR SELECT TO recordant_console USING (true);
CREATE POLICY console_holds ON versions FOR SELECT TO recordant_console USING (true);
GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;
CREATE FUNCTION console_files_to_hold() RETURNS TABLE (company_id varchar(26))
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    WITH wanted AS (
        SELECT DISTINCT o.company_id, o.storage_key
        FROM held_documents h
        JOIN versions v ON v.company_id = h.company_id AND v.document_id = h.document_id
        JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
    )
    SELECT w.company_id FROM wanted w
    WHERE NOT EXISTS (SELECT 1 FROM held_files f WHERE f.company_id = w.company_id AND f.storage_key = w.storage_key)
    UNION
    SELECT f.company_id FROM held_files f
    WHERE NOT EXISTS (SELECT 1 FROM wanted w WHERE w.company_id = f.company_id AND w.storage_key = f.storage_key)
$$;
REVOKE ALL ON FUNCTION console_files_to_hold() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION console_files_to_hold() TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;
