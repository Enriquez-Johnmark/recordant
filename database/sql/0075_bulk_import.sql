-- Importing many files at once (W15.4, D-220): what a company admin chose to
-- bring in, and what became of each file.
--
-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint, ban-drop-not-null
-- The check on upload_attachments makes room for a file that is filed without
-- a Link and is otherwise the same. No company works on the app yet.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- 1. An import, seen by whoever started it alone: its paths may name Folders
--    that are closed to other admins.
CREATE TABLE imports (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    started_by bigint NOT NULL REFERENCES users (id),
    started_at timestamptz NOT NULL DEFAULT now(),
    -- The Folder everything goes into; none once that was deleted.
    folder_id varchar(26),
    -- When the last file was done, or it was stopped, or nobody carried on
    -- with it. The report goes 90 days after that.
    ended_at timestamptz,
    PRIMARY KEY (company_id, id),
    CONSTRAINT imports_folder FOREIGN KEY (company_id, folder_id) REFERENCES folders (company_id, id)
        ON DELETE SET NULL (folder_id)
);
CREATE INDEX imports_by_starter ON imports (started_by);
CREATE INDEX imports_by_folder ON imports (company_id, folder_id) WHERE folder_id IS NOT NULL;

-- 2. Each of its files, and where it goes.
CREATE TABLE import_files (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    import_id varchar(26) NOT NULL,
    number bigint NOT NULL CHECK (number BETWEEN 1 AND 10000),
    -- Within what was chosen, with "/" between the names.
    path text NOT NULL CHECK (length(path) BETWEEN 1 AND 1000),
    size_bytes bigint NOT NULL CHECK (size_bytes >= 0),
    -- Why it is not even sent.
    left_out text CHECK (left_out IN ('empty', 'too_large')),
    folder_id varchar(26),
    document_type_id varchar(26),
    file_as text CHECK (file_as IN ('official', 'draft')),
    -- The title and the details of the CSV file, as typed, until it is filed.
    typed jsonb CHECK (jsonb_typeof(typed) = 'object'),
    upload_id varchar(26),
    PRIMARY KEY (company_id, import_id, number),
    CONSTRAINT import_files_import FOREIGN KEY (company_id, import_id) REFERENCES imports (company_id, id)
        ON DELETE CASCADE,
    CONSTRAINT import_files_left_out_is_not_sent CHECK (left_out IS NULL OR upload_id IS NULL),
    -- A permanent delete takes the upload, and this with it (D-155).
    CONSTRAINT import_files_upload FOREIGN KEY (company_id, upload_id) REFERENCES uploads (company_id, id)
        ON DELETE CASCADE,
    CONSTRAINT import_files_folder FOREIGN KEY (company_id, folder_id) REFERENCES folders (company_id, id)
        ON DELETE SET NULL (folder_id),
    CONSTRAINT import_files_document_type FOREIGN KEY (company_id, document_type_id)
        REFERENCES document_types (company_id, id) ON DELETE SET NULL (document_type_id)
);
CREATE UNIQUE INDEX import_files_by_upload ON import_files (company_id, upload_id) WHERE upload_id IS NOT NULL;
CREATE INDEX import_files_by_folder ON import_files (company_id, folder_id) WHERE folder_id IS NOT NULL;
CREATE INDEX import_files_by_type ON import_files (company_id, document_type_id) WHERE document_type_id IS NOT NULL;

ALTER TABLE imports ENABLE ROW LEVEL SECURITY;
ALTER TABLE imports FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON imports TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
ALTER TABLE import_files ENABLE ROW LEVEL SECURITY;
ALTER TABLE import_files FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON import_files TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, INSERT, UPDATE (ended_at) ON imports TO recordant_app;
GRANT SELECT, INSERT, UPDATE (upload_id) ON import_files TO recordant_app;
-- The worker files them, ends an import nobody carries on with, and removes
-- old reports.
GRANT SELECT (company_id, id, started_at, ended_at), UPDATE (ended_at), DELETE ON imports TO recordant_worker;
GRANT SELECT, UPDATE (typed, upload_id) ON import_files TO recordant_worker;
GRANT SELECT, DELETE ON imports, import_files TO recordant_purge;
CREATE TRIGGER imports_read_only_while_leaving BEFORE INSERT ON imports
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();
CREATE TRIGGER import_files_read_only_while_leaving BEFORE INSERT ON import_files
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 3. An upload that was given up halfway takes nothing along: the file is
--    still to be sent.
CREATE FUNCTION a_file_is_still_to_be_sent() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    UPDATE import_files f SET upload_id = NULL
    WHERE f.company_id = OLD.company_id AND f.upload_id = OLD.id;
    RETURN OLD;
END
$$;
REVOKE ALL ON FUNCTION a_file_is_still_to_be_sent() FROM PUBLIC;
CREATE TRIGGER uploads_given_up_are_still_to_be_sent
    BEFORE DELETE ON uploads
    FOR EACH ROW WHEN (OLD.status = 'uploading' AND OLD.document_id IS NULL)
    EXECUTE FUNCTION a_file_is_still_to_be_sent();
GRANT UPDATE (upload_id) ON import_files TO recordant_purge;

-- 4. A file of an import is filed where it says without a Link.
ALTER TABLE upload_attachments
    ALTER COLUMN link_type_id DROP NOT NULL,
    DROP CONSTRAINT upload_attachments_join_one,
    ADD CONSTRAINT upload_attachments_join_one CHECK (
        num_nonnulls(contact_id, project_id) = CASE WHEN link_type_id IS NULL THEN 0 ELSE 1 END);

-- 5. What became of each file, for whoever started the import. Each role sees
--    its own rows, as in the tables themselves.
CREATE VIEW import_results WITH (security_invoker = true, security_barrier = true) AS
    SELECT f.company_id, f.import_id, f.number, f.path,
           CASE
               WHEN f.left_out IS NOT NULL THEN 'left_out'
               WHEN u.id IS NULL OR u.status = 'uploading' THEN
                   CASE WHEN i.ended_at IS NULL THEN 'to_send' ELSE 'not_sent' END
               WHEN u.status = 'quarantined' THEN 'checking'
               WHEN u.status = 'held' THEN 'held'
               WHEN u.status = 'rejected' THEN 'refused'
               -- The Document that was there already is used instead (W3.8).
               WHEN d.status = 'inbox' AND d.put_aside_at IS NOT NULL THEN 'put_aside'
               WHEN d.status = 'inbox' THEN 'inbox'
               ELSE 'filed'
           END AS state,
           coalesce(f.left_out, u.reject_reason) AS reason, u.document_id
    FROM import_files f
    JOIN imports i ON i.company_id = f.company_id AND i.id = f.import_id
    LEFT JOIN uploads u ON u.company_id = f.company_id AND u.id = f.upload_id
    LEFT JOIN documents d ON d.company_id = u.company_id AND d.id = u.document_id;
GRANT SELECT ON import_results TO recordant_app;

-- 6. The worker files a Document with the details of the CSV file.
GRANT UPDATE (title, type_details, reference, document_date, amount, currency, expiry_date, event_date)
    ON documents TO recordant_worker;

-- 7. Files of an import are checked from a queue of their own, behind what
--    people send themselves (as 0070).
ALTER POLICY own_queue ON jobs
    USING (queue::text IN ('scan', 'scan-later', 'read', 'read-later'))
    WITH CHECK (queue::text IN ('scan', 'scan-later', 'read', 'read-later'));
ALTER POLICY own_queue ON failed_jobs
    USING (queue::text IN ('scan', 'scan-later', 'read', 'read-later'))
    WITH CHECK (queue::text IN ('scan', 'scan-later', 'read', 'read-later'));

-- 8. A company that left (W7.3): as in 0067, and these rows go too.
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
        'document_links', 'document_relations', 'upload_attachments', 'import_files', 'imports', 'uploads', 'derived_files', 'original_files',
        'version_states', 'versions', 'shared_files', 'documents', 'projects', 'contact_people', 'contacts',
        'link_types', 'sensitivity_folders', 'document_type_folders', 'document_type_fields', 'document_types',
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
        idle_minutes = NULL, project_word = NULL, project_words = NULL,
        leaving_at = coalesce(c.leaving_at, now()), deleted_at = now(), deleted_counts = v_counts
    WHERE c.id = v_company;
END
$$;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
