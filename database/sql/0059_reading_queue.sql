-- The reading of files (W4.3, D-203): how much of a long one was read, an
-- admin's wish to have one read again, and how many pages were read from
-- pictures each month.
--
-- squawk-ignore-file prefer-text-field, constraint-missing-not-valid, ban-drop-constraint, require-concurrent-index-creation
-- Ids are the framework's ULIDs, 26 characters like everywhere else. The
-- check dropped and the index are on a table that is as new as this.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- 1. A file longer than we read ends before its last page, and its people
--    are told so. `asked_at` is set until its text is read again.
ALTER TABLE version_texts DROP CONSTRAINT version_texts_check2;
ALTER TABLE version_texts
    ADD COLUMN asked_at timestamptz,
    ADD CONSTRAINT version_texts_read_has_pages CHECK (state <> 'read' OR pages IS NOT NULL);
CREATE INDEX version_texts_waiting ON version_texts (company_id)
    WHERE state = 'reading' OR asked_at IS NOT NULL;

ALTER POLICY company_isolation ON version_texts TO recordant_app, recordant_purge, recordant_worker;
GRANT SELECT (company_id, version_id, state, pages, pages_done, asked_at), UPDATE (asked_at) ON version_texts TO recordant_app;
GRANT UPDATE (asked_at) ON version_texts TO recordant_worker;
-- Text that is read again takes the place of the old, page by page, so that
-- a search never misses it meanwhile. The worker still reads no page back.
GRANT SELECT (company_id, version_id, page), UPDATE (body, read_from, sure) ON page_texts TO recordant_worker;

-- 2. The page meter (D-097). It counts what was read, and stays when a
--    Version goes or is read again.
CREATE TABLE pages_read (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    -- Its first day, in Manila.
    month date NOT NULL CHECK (month = date_trunc('month', month)::date),
    pages bigint NOT NULL CHECK (pages > 0),
    PRIMARY KEY (company_id, month)
);
ALTER TABLE pages_read ENABLE ROW LEVEL SECURITY;
ALTER TABLE pages_read FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON pages_read
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT ON pages_read TO recordant_app;
GRANT SELECT, INSERT, UPDATE (pages) ON pages_read TO recordant_worker;
GRANT SELECT, DELETE ON pages_read TO recordant_purge;

-- 3. A company that left (W7.3): as in 0057, and the page meter goes too.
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
        'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
        'document_links', 'document_relations', 'upload_attachments', 'uploads', 'derived_files', 'original_files',
        'version_states', 'versions', 'shared_files', 'documents', 'projects', 'contact_people', 'contacts',
        'link_types', 'sensitivity_folders', 'document_type_folders', 'document_type_fields', 'document_types',
        'folder_grants', 'folders', 'invitations', 'memberships', 'roles', 'pages_read'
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
        idle_minutes = NULL, project_word = NULL, project_words = NULL,
        leaving_at = coalesce(c.leaving_at, now()), deleted_at = now(), deleted_counts = v_counts
    WHERE c.id = v_company;
END
$$;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
