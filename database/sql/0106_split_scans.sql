-- Splitting one scan that holds several papers (W14.4, D-249).
--
-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint
-- What is added here is empty in every row, and no client uses the app yet.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. What each page says of where a new paper begins, a letter for each: s for
--    our separator sheet, b for an empty side, p for any other. It is a
--    proposal, as everything here is, for the person whose Inbox it is in.
ALTER TABLE version_findings
    ADD COLUMN papers text CHECK (papers ~ '^[spb]{1,200}$');
GRANT UPDATE (papers) ON version_findings TO recordant_worker;

-- 2. The papers a scan was split into: one row for each. A paper is an upload
--    of its own, which the worker makes of the scan's pages and then checks as
--    any other. Which pages, and of which file, stays with it for good, also
--    when the scan is not there any more.
CREATE TABLE scan_parts (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    -- The Document that is the scan. Empty once it was put back in the Inbox,
    -- or is deleted.
    scan_id varchar(26),
    -- Empty once the paper is deleted.
    upload_id varchar(26),
    scan_sha256 text NOT NULL CHECK (scan_sha256 ~ '^[0-9a-f]{64}$'),
    pages text NOT NULL CHECK (length(pages) <= 800 AND pages ~ '^[1-9][0-9]*(-[1-9][0-9]*)?(,[1-9][0-9]*(-[1-9][0-9]*)?)*$'),
    split_by bigint NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    -- The paper was deleted for good, so the scan, which shows it, goes too.
    deleted boolean NOT NULL DEFAULT false,
    PRIMARY KEY (company_id, id),
    CONSTRAINT scan_parts_one_for_each_upload UNIQUE (company_id, upload_id),
    FOREIGN KEY (company_id, scan_id) REFERENCES documents (company_id, id) ON DELETE SET NULL (scan_id),
    FOREIGN KEY (company_id, upload_id) REFERENCES uploads (company_id, id) ON DELETE SET NULL (upload_id)
);
CREATE INDEX scan_parts_of_a_scan ON scan_parts (company_id, scan_id);
CREATE INDEX scan_parts_split_by ON scan_parts (split_by);
ALTER TABLE scan_parts ENABLE ROW LEVEL SECURITY;
ALTER TABLE scan_parts FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON scan_parts TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, INSERT, UPDATE (scan_id) ON scan_parts TO recordant_app;
GRANT SELECT ON scan_parts TO recordant_worker;
GRANT SELECT, UPDATE (deleted), DELETE ON scan_parts TO recordant_purge;
CREATE TRIGGER scan_parts_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON scan_parts
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 3. A scan that was split is out of the Inbox and is kept: its 30 days never
--    end. It goes when one of its papers is deleted for good, whose pages it
--    has.
ALTER TABLE documents
    DROP CONSTRAINT documents_put_aside_for_check,
    ADD CONSTRAINT documents_put_aside_for_check CHECK (put_aside_for IN ('same_file', 'not_needed', 'split'));

GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;

CREATE OR REPLACE FUNCTION purge_trashed_document(p_document varchar(26), p_erase boolean)
    RETURNS TABLE (storage_key text)
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
DECLARE
    v_company varchar(26) := app_company_id();
    v_versions varchar(26)[];
    v_keys text[];
    -- One of the papers it was split into is gone for good.
    v_paper_gone boolean := EXISTS (SELECT 1 FROM scan_parts p
                                    WHERE p.company_id = v_company AND p.scan_id = p_document AND p.deleted);
BEGIN
    IF NOT EXISTS (SELECT 1 FROM documents d
                   WHERE d.company_id = v_company AND d.id = p_document
                     AND (d.trashed_at IS NOT NULL
                          OR CASE d.put_aside_for WHEN 'split' THEN v_paper_gone
                                                  ELSE d.put_aside_at < now() - interval '30 days' END)) THEN
        RAISE EXCEPTION 'only what is in Trash, or was out of the Inbox for 30 days, can be deleted permanently'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    v_versions := ARRAY(SELECT v.id FROM versions v WHERE v.company_id = v_company AND v.document_id = p_document);
    v_keys := ARRAY(
        SELECT o.storage_key FROM original_files o WHERE o.company_id = v_company AND o.version_id = ANY (v_versions)
        UNION
        SELECT f.storage_key FROM derived_files f WHERE f.company_id = v_company AND f.version_id = ANY (v_versions)
        UNION
        SELECT s.storage_key FROM shared_files s WHERE s.company_id = v_company AND s.document_id = p_document);
    IF p_erase THEN
        PERFORM blank_payloads(ARRAY(
            SELECT l.id FROM activity_log l
            WHERE l.company_id = v_company
              AND ((l.subject_type = 'document' AND l.subject_id = p_document)
                   OR (l.subject_type = 'version' AND l.subject_id = ANY (v_versions))
                   -- A Version of it that was deleted before: its entries are
                   -- the Document's in the chain, whatever became of the one
                   -- that says so.
                   OR l.id IN (SELECT c.entry_id FROM activity_chain c
                               WHERE c.company_id = v_company AND c.document_id = p_document)
                   OR (l.subject_type = 'version'
                       AND l.subject_id IN (
                           SELECT gone.subject_id FROM activity_log gone
                           JOIN activity_payloads gp ON gp.company_id = gone.company_id AND gp.entry_id = gone.id
                           WHERE gone.company_id = v_company AND gone.action = 'version.permanently_deleted'
                             AND gp.payload ->> 'document_id' = p_document)))));
    END IF;
    DELETE FROM derived_files f WHERE f.company_id = v_company AND f.version_id = ANY (v_versions);
    DELETE FROM original_files o WHERE o.company_id = v_company AND o.version_id = ANY (v_versions);
    DELETE FROM version_states s WHERE s.company_id = v_company AND s.version_id = ANY (v_versions);
    DELETE FROM versions v WHERE v.company_id = v_company AND v.id = ANY (v_versions);
    UPDATE scan_parts p SET deleted = true
    FROM uploads u
    WHERE p.company_id = v_company AND u.company_id = v_company AND u.id = p.upload_id
      AND u.document_id = p_document AND u.for_document_id IS NULL;
    DELETE FROM uploads u
    WHERE u.company_id = v_company AND (u.document_id = p_document OR u.for_document_id = p_document);
    DELETE FROM documents d
    WHERE d.company_id = v_company AND d.id = p_document
      AND (d.trashed_at IS NOT NULL
           OR CASE d.put_aside_for WHEN 'split' THEN v_paper_gone
                                   ELSE d.put_aside_at < now() - interval '30 days' END);
    -- Restored meanwhile: everything above rolls back with this.
    IF NOT FOUND THEN
        RAISE EXCEPTION 'only what is in Trash, or was out of the Inbox for 30 days, can be deleted permanently'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    DELETE FROM scan_parts p WHERE p.company_id = v_company AND p.scan_id IS NULL AND p.upload_id IS NULL;
    RETURN QUERY SELECT unnest(v_keys);
END
$$;


CREATE OR REPLACE FUNCTION purge_trashed_version(p_version varchar(26), p_erase boolean)
    RETURNS TABLE (storage_key text)
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
DECLARE
    v_company varchar(26) := app_company_id();
    v_document varchar(26);
    v_sha256 text;
    v_keys text[];
BEGIN
    SELECT s.document_id, o.sha256 INTO v_document, v_sha256
    FROM version_states s
    JOIN documents d ON d.company_id = s.company_id AND d.id = s.document_id
    JOIN original_files o ON o.company_id = s.company_id AND o.version_id = s.version_id
    WHERE s.company_id = v_company AND s.version_id = p_version
      AND s.trashed_at IS NOT NULL AND d.trashed_at IS NULL;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'only what is in Trash can be deleted permanently'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    v_keys := ARRAY(
        SELECT o.storage_key FROM original_files o WHERE o.company_id = v_company AND o.version_id = p_version
        UNION
        SELECT f.storage_key FROM derived_files f WHERE f.company_id = v_company AND f.version_id = p_version);
    IF EXISTS (SELECT 1 FROM versions v
               JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
               WHERE v.company_id = v_company AND v.document_id = v_document AND v.id <> p_version
                 AND o.sha256 = v_sha256) THEN
        v_sha256 := NULL;
    END IF;
    IF p_erase THEN
        PERFORM blank_payloads(ARRAY(
            SELECT l.id FROM activity_log l
            LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
            WHERE l.company_id = v_company
              AND ((l.subject_type = 'version' AND l.subject_id = p_version)
                   OR (l.action = 'document.uploaded' AND l.subject_id = v_document
                       AND p.payload ->> 'sha256' = v_sha256))));
    END IF;
    DELETE FROM derived_files f WHERE f.company_id = v_company AND f.version_id = p_version;
    DELETE FROM original_files o WHERE o.company_id = v_company AND o.version_id = p_version;
    DELETE FROM version_states s
    WHERE s.company_id = v_company AND s.version_id = p_version AND s.trashed_at IS NOT NULL;
    -- Restored meanwhile: everything above rolls back with this.
    IF NOT FOUND THEN
        RAISE EXCEPTION 'only what is in Trash can be deleted permanently'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    DELETE FROM versions v WHERE v.company_id = v_company AND v.id = p_version;
    UPDATE scan_parts p SET deleted = true
    FROM uploads u
    WHERE p.company_id = v_company AND u.company_id = v_company AND u.id = p.upload_id
      AND u.document_id = v_document AND u.for_document_id IS NULL AND u.sha256 = v_sha256;
    DELETE FROM uploads u
    WHERE u.company_id = v_company AND u.document_id = v_document AND u.sha256 = v_sha256;
    DELETE FROM scan_parts p WHERE p.company_id = v_company AND p.scan_id IS NULL AND p.upload_id IS NULL;
    RETURN QUERY SELECT unnest(v_keys);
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
        'share_link_openings', 'share_links', 'webhook_events', 'webhooks', 'connections', 'support_access_folders', 'support_accesses', 'pack_parts', 'company_packs', 'disposal_items', 'disposals', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
        'fact_meanings', 'fact_sources', 'facts', 'record_checklists', 'checklist_types', 'checklists', 'document_links', 'document_relations', 'upload_attachments', 'import_files', 'imports', 'scan_parts', 'uploads', 'document_requests', 'derived_files', 'original_files',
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
        idle_minutes = NULL, sign_in_provider = NULL, sign_in_organisation = NULL, project_word = NULL, project_words = NULL, share_links = 'nobody',
        leaving_at = coalesce(c.leaving_at, now()), deleted_at = now(), deleted_counts = v_counts
    WHERE c.id = v_company;
END
$$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
