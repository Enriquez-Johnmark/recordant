-- Disposal with a second admin and a certificate (W11.3, D-237).
-- squawk-ignore-file prefer-bigint-over-int
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. A disposal: prepared by one admin, and done or cancelled once.
CREATE TABLE disposals (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    prepared_by bigint NOT NULL REFERENCES users (id),
    prepared_at timestamptz NOT NULL DEFAULT now(),
    state text NOT NULL DEFAULT 'prepared' CONSTRAINT disposals_state_is_known
        CHECK (state IN ('prepared', 'done', 'cancelled')),
    decided_by bigint REFERENCES users (id),
    decided_at timestamptz,
    -- No other admin managed all of its Folders when it was approved.
    alone boolean NOT NULL DEFAULT false,
    PRIMARY KEY (company_id, id),
    CONSTRAINT disposals_say_who_decided CHECK (
        (decided_by IS NULL) = (state = 'prepared') AND (decided_by IS NULL) = (decided_at IS NULL)),
    -- Whoever prepared it approves it only when nobody else could.
    CONSTRAINT disposals_need_a_second_admin CHECK (state <> 'done' OR (decided_by = prepared_by) = alone)
);

-- 2. What is in it. No reference to the Document: this outlives it. Its title
--    stays with the Activity log's entry alone, where an erasure finds it.
CREATE TABLE disposal_items (
    company_id varchar(26) NOT NULL,
    disposal_id varchar(26) NOT NULL,
    document_id varchar(26) NOT NULL CHECK (document_id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    -- The Folder it was in when this was prepared, then when it was deleted.
    folder_id varchar(26) NOT NULL CHECK (folder_id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    -- What allowed it, written when it is deleted.
    type_name text,
    keep_years integer,
    keep_from text,
    keep_source text,
    counted_from date,
    kept_until date,
    versions jsonb,
    PRIMARY KEY (company_id, disposal_id, document_id),
    CONSTRAINT disposal_items_disposal
        FOREIGN KEY (company_id, disposal_id) REFERENCES disposals (company_id, id),
    CONSTRAINT disposal_items_say_all_or_nothing CHECK (
        num_nonnulls(type_name, keep_years, keep_from, keep_source, counted_from, kept_until, versions) IN (0, 7))
);
CREATE INDEX disposal_items_by_document ON disposal_items (company_id, document_id);

CREATE FUNCTION disposals_in_order() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF OLD.state <> 'prepared' OR NEW.state = 'prepared' THEN
            RAISE EXCEPTION 'a disposal is decided once'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
        NEW.decided_at := now();
        IF NEW.state = 'done' AND EXISTS (
            SELECT 1 FROM disposal_items i
            WHERE i.company_id = NEW.company_id AND i.disposal_id = NEW.id
              AND (i.type_name IS NULL OR EXISTS (
                  SELECT 1 FROM documents d WHERE d.company_id = i.company_id AND d.id = i.document_id))) THEN
            RAISE EXCEPTION 'a disposal is done once all that is in it is deleted'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
    ELSIF NEW.state <> 'prepared' THEN
        RAISE EXCEPTION 'a disposal is prepared before it is decided'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM memberships m
                   JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
                   WHERE m.company_id = NEW.company_id AND m.deactivated_at IS NULL AND 'admin' = ANY (r.abilities)
                     AND m.user_id = CASE TG_OP WHEN 'INSERT' THEN NEW.prepared_by ELSE NEW.decided_by END) THEN
        RAISE EXCEPTION 'only an admin prepares or decides a disposal'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION disposals_in_order() FROM PUBLIC;
CREATE TRIGGER disposals_in_order BEFORE INSERT OR UPDATE ON disposals
    FOR EACH ROW EXECUTE FUNCTION disposals_in_order();

-- What a disposal that is decided says is never changed.
CREATE FUNCTION disposal_is_open() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM disposals s
                   WHERE s.company_id = coalesce(NEW.company_id, OLD.company_id)
                     AND s.id = coalesce(NEW.disposal_id, OLD.disposal_id) AND s.state = 'prepared') THEN
        RAISE EXCEPTION 'what a disposal says is not changed once it is decided'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF TG_OP = 'INSERT' AND (SELECT count(*) FROM disposal_items i
                             WHERE i.company_id = NEW.company_id AND i.disposal_id = NEW.disposal_id) >= 100 THEN
        RAISE EXCEPTION 'a disposal has 100 Documents at most'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN coalesce(NEW, OLD);
END
$$;
REVOKE ALL ON FUNCTION disposal_is_open() FROM PUBLIC;
-- The purge role removes all of a company that left (D-200).
CREATE TRIGGER disposal_is_open BEFORE INSERT OR UPDATE OR DELETE ON disposal_items
    FOR EACH ROW WHEN (current_user <> 'recordant_purge') EXECUTE FUNCTION disposal_is_open();

ALTER TABLE disposals ENABLE ROW LEVEL SECURITY;
ALTER TABLE disposals FORCE ROW LEVEL SECURITY;
ALTER TABLE disposal_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE disposal_items FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON disposals TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
CREATE POLICY company_isolation ON disposal_items TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, DELETE ON disposals, disposal_items TO recordant_purge;
GRANT SELECT, INSERT (company_id, id, prepared_by), UPDATE (state, decided_by, alone) ON disposals TO recordant_app;
GRANT SELECT, INSERT (company_id, disposal_id, document_id, folder_id),
      UPDATE (folder_id, type_name, keep_years, keep_from, keep_source, counted_from, kept_until, versions), DELETE
    ON disposal_items TO recordant_app;
CREATE TRIGGER disposals_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON disposals
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();
CREATE TRIGGER disposal_items_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON disposal_items
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 3. Which disposals an admin may know of: those with nothing in them that
--    they may not. A Document that is there is asked by its Folder now; one
--    that is deleted, by the Folder it was in, and once that is gone too by
--    whether it was Confidential, as its entry in the Activity log is.
--    Callers have asked whether the person is an admin. With `p_only`, only
--    that one is looked at: OFFSET 0 has each asked by itself, where a join
--    would read what was in all of them.
CREATE FUNCTION disposals_seen_by(p_user bigint, p_only varchar DEFAULT NULL) RETURNS TABLE (disposal_id varchar(26))
    LANGUAGE sql STABLE SECURITY INVOKER SET search_path = public
    AS $$
    WITH a AS MATERIALIZED (SELECT folder_id FROM folder_access(p_user) WHERE level_rank = 3)
    SELECT s.id FROM disposals s
    WHERE (p_only IS NULL OR s.id = p_only) AND NOT EXISTS (
        SELECT 1 FROM disposal_items i
        LEFT JOIN documents d ON d.company_id = i.company_id AND d.id = i.document_id
        LEFT JOIN folders f ON f.company_id = i.company_id AND f.id = i.folder_id
        WHERE i.company_id = s.company_id AND i.disposal_id = s.id AND NOT CASE
            WHEN d.id IS NOT NULL THEN coalesce(d.folder_id IN (SELECT folder_id FROM a), false)
            WHEN f.id IS NOT NULL THEN f.id IN (SELECT folder_id FROM a)
            ELSE NOT EXISTS (
                SELECT 1 FROM activity_log l
                JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
                WHERE l.company_id = i.company_id AND l.subject_type = 'folder' AND l.subject_id = i.folder_id
                  AND l.action = 'folder.deleted'
                  AND (p.payload ->> 'confidential' = 'true' OR p.redacted_at IS NOT NULL))
        END
        OFFSET 0)
$$;
REVOKE ALL ON FUNCTION disposals_seen_by(bigint, varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION disposals_seen_by(bigint, varchar) TO recordant_app;

-- 4. A company that leaves takes them along (D-200).
GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;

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
        'support_access_folders', 'support_accesses', 'disposal_items', 'disposals', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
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
