-- The exports a company's admins make themselves (W9.6, D-212). The ZIP file
-- is in storage for 7 days; what is here says who asked for it, how it went
-- and until when it can be fetched.
--
-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint
-- The check on activity_log makes room for one more kind of entry and is
-- otherwise the same. It has to hold for every entry from the start, and no
-- company works on the app yet.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

CREATE TABLE company_exports (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    asked_by bigint NOT NULL REFERENCES users (id),
    asked_at timestamptz NOT NULL,
    -- Withdrawn: something in it was disposed of or erased after it was
    -- asked for, so nobody gets it any more.
    state text NOT NULL DEFAULT 'waiting'
        CHECK (state IN ('waiting', 'running', 'ready', 'failed', 'withdrawn')),
    storage_key text,
    size_bytes bigint CHECK (size_bytes > 0),
    documents bigint CHECK (documents >= 0),
    files bigint CHECK (files >= 0),
    -- Files that are missing or not as they were accepted.
    problems bigint CHECK (problems >= 0),
    until timestamptz,
    PRIMARY KEY (company_id, id),
    CONSTRAINT company_exports_ready_says_what_it_is CHECK (
        state <> 'ready' OR (storage_key IS NOT NULL AND size_bytes IS NOT NULL AND documents IS NOT NULL
                             AND files IS NOT NULL AND problems IS NOT NULL AND until IS NOT NULL)
    )
);
-- One at a time.
CREATE UNIQUE INDEX company_exports_one_at_a_time ON company_exports (company_id)
    WHERE state IN ('waiting', 'running');
CREATE INDEX company_exports_asked_by ON company_exports (asked_by);
ALTER TABLE company_exports ENABLE ROW LEVEL SECURITY;
ALTER TABLE company_exports FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON company_exports TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, INSERT, UPDATE (state, storage_key, size_bytes, documents, files, problems, until)
    ON company_exports TO recordant_app;
-- The worker removes the files of those that were withdrawn, and may know no
-- more of them.
GRANT SELECT (company_id, state, storage_key) ON company_exports TO recordant_worker;
GRANT SELECT, DELETE ON company_exports TO recordant_purge;
CREATE TRIGGER company_exports_in_the_companys_folder
    BEFORE INSERT OR UPDATE OF company_id, storage_key ON company_exports
    FOR EACH ROW WHEN (NEW.storage_key IS NOT NULL) EXECUTE FUNCTION refuse_a_file_of_another_company();

-- 1. Fetching one takes every record away, so its entry records where from,
--    as the export of the log does (D-162). It is about the company.
ALTER TABLE activity_log
    DROP CONSTRAINT activity_log_only_access_records_where_from,
    ADD CONSTRAINT activity_log_only_access_records_where_from CHECK (
        CASE WHEN action IN ('activity.exported', 'company.export_downloaded')
            THEN version IS NULL AND bucket IS NULL AND ip IS NOT NULL AND device IS NOT NULL
                AND actor_id IS NOT NULL AND subject_id IS NULL
                AND subject_type IS NOT DISTINCT FROM
                    CASE action WHEN 'activity.exported' THEN 'activity_log' ELSE 'company' END
            ELSE (version IS NULL AND ip IS NULL AND device IS NULL AND bucket IS NULL)
                OR (version IS NOT NULL AND ip IS NOT NULL AND device IS NOT NULL
                    AND actor_id IS NOT NULL AND subject_type = 'document' AND subject_id IS NOT NULL)
        END
    );

-- 2. A company that left (W7.3): as in 0061, and these rows go too.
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
