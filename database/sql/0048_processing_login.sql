-- The processing server's own login (W3.5, D-189, D-099). The jobs that
-- check and remove files run as recordant_worker, never as the app: whoever
-- takes over that server, through a file made to break a tool, finds no
-- password, second step, session, reset link or title there.
--
-- It is held to one company at a time by the same policies as the app, and
-- has the columns those jobs use, no more. tests/schema.rs has the list.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- 1. The role, made like the others (0002): production lets it log in when
--    the server is set up (database/provision.sql).
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'recordant_worker') THEN
        BEGIN
            CREATE ROLE recordant_worker NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE;
        EXCEPTION
            WHEN unique_violation OR duplicate_object THEN
                NULL; -- another database on this server created it at the same moment
            WHEN insufficient_privilege THEN
                RAISE EXCEPTION 'role recordant_worker does not exist, and % cannot create it', current_user
                    USING HINT = 'A database administrator must run database/provision.sql first.';
        END;
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_roles
        WHERE rolname = 'recordant_worker' AND (rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb)
    ) THEN
        RAISE EXCEPTION 'role recordant_worker exists with SUPERUSER, BYPASSRLS, CREATEROLE or CREATEDB; refusing to continue';
    END IF;
END
$$;

GRANT USAGE ON SCHEMA public TO recordant_worker;

-- 2. The queue. Emails wait in the same tables, with the links in them that
--    sign people in, so each login sees what it works on: the worker its own
--    queue, the app all of them.
ALTER TABLE jobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE failed_jobs ENABLE ROW LEVEL SECURITY;
CREATE POLICY every_queue ON jobs TO recordant_app USING (true) WITH CHECK (true);
CREATE POLICY every_queue ON failed_jobs TO recordant_app USING (true) WITH CHECK (true);
CREATE POLICY own_queue ON jobs TO recordant_worker USING (queue = 'scan') WITH CHECK (queue = 'scan');
CREATE POLICY own_queue ON failed_jobs TO recordant_worker USING (queue = 'scan') WITH CHECK (queue = 'scan');
GRANT SELECT, INSERT, UPDATE, DELETE ON jobs, failed_jobs TO recordant_worker;
GRANT USAGE ON SEQUENCE jobs_id_seq, failed_jobs_id_seq TO recordant_worker;

-- 3. One company at a time, on the tables those jobs use.
DO $$
DECLARE
    table_name text;
BEGIN
    FOREACH table_name IN ARRAY ARRAY[
        'activity_log', 'activity_payloads', 'contacts', 'derived_files', 'document_links',
        'document_type_fields', 'document_types', 'documents', 'folder_grants', 'folders',
        'link_types', 'memberships', 'original_files', 'projects', 'roles', 'upload_attachments',
        'uploads', 'version_states', 'versions'
    ] LOOP
        EXECUTE format('ALTER POLICY company_isolation ON %I TO recordant_app, recordant_purge, recordant_worker', table_name);
    END LOOP;
END
$$;

-- The upload, and the Document and Version its file becomes.
GRANT SELECT ON uploads, upload_attachments TO recordant_worker;
GRANT UPDATE (status, sha256, reject_reason, document_id, updated_at) ON uploads TO recordant_worker;
GRANT SELECT (company_id, id, status, folder_id, document_type_id, trashed_at, versions_made) ON documents TO recordant_worker;
GRANT INSERT (company_id, id, title, created_by) ON documents TO recordant_worker;
GRANT UPDATE (status, document_type_id, folder_id, sensitivity, filed_by, filed_at, updated_at, versions_made)
    ON documents TO recordant_worker;
GRANT SELECT, INSERT ON versions, original_files TO recordant_worker;
GRANT SELECT ON derived_files TO recordant_worker;
GRANT SELECT, INSERT ON version_states TO recordant_worker;
-- The second column is for the Version its trigger marks superseded.
GRANT UPDATE (state, changed_at) ON version_states TO recordant_worker;

-- Whether the person may still put it there (D-158, D-180): levels, never
-- the names of people, roles or Folders.
GRANT SELECT (company_id, user_id, role_id, deactivated_at) ON memberships TO recordant_worker;
GRANT SELECT (company_id, id, abilities) ON roles TO recordant_worker;
GRANT SELECT (company_id, id, parent_id, acl_folder_id, confidential) ON folders TO recordant_worker;
GRANT SELECT (company_id, folder_id, user_id, role_id, level) ON folder_grants TO recordant_worker;
GRANT EXECUTE ON FUNCTION folder_role_paths(), folder_access_paths(bigint), folder_access(bigint) TO recordant_worker;

-- Filing a file attached to a Contact or a Project.
GRANT SELECT ON document_types, document_type_fields, link_types TO recordant_worker;
GRANT SELECT (company_id, id, deleted_at) ON contacts, projects TO recordant_worker;
GRANT INSERT ON document_links TO recordant_worker;
-- Holding a row until the commit (D-176) takes the right to update it. This
-- column is the one that gives nothing more: the policy keeps it as it is.
GRANT UPDATE (company_id) ON folders, document_types, link_types, contacts, projects TO recordant_worker;

-- Its entries in the Activity log, which it adds and never reads.
GRANT INSERT ON activity_log, activity_payloads TO recordant_worker;
GRANT EXECUTE ON FUNCTION
    activity_add(varchar, varchar, bigint, text, text, varchar, jsonb, integer, inet, text, timestamptz)
    TO recordant_worker;
-- The chain's functions are its own role's to give (0035).
SET LOCAL ROLE recordant_chain;
GRANT EXECUTE ON FUNCTION chain_new_entries() TO recordant_worker;
RESET ROLE;

-- The one log writer (0037): the guard links the worker's entries last of
-- all, as it does the app's. The rest is as it was.
CREATE OR REPLACE FUNCTION activity_add(
    p_company varchar(26), p_id varchar(26), p_actor bigint, p_action text,
    p_subject_type text, p_subject_id varchar(26), p_payload jsonb,
    p_version integer DEFAULT NULL, p_ip inet DEFAULT NULL, p_device text DEFAULT NULL,
    p_bucket timestamptz DEFAULT NULL
) RETURNS void
    LANGUAGE plpgsql VOLATILE SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF p_version IS NULL AND p_ip IS NULL THEN
        INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id)
        VALUES (p_company, p_id, p_actor, p_action, p_subject_type, p_subject_id);
    ELSE
        INSERT INTO activity_log
            (company_id, id, actor_id, action, subject_type, subject_id, version, ip, device, bucket)
        VALUES
            (p_company, p_id, p_actor, p_action, p_subject_type, p_subject_id, p_version, p_ip, p_device, p_bucket)
        ON CONFLICT (company_id, actor_id, action, subject_type, subject_id, version, bucket)
            WHERE bucket IS NOT NULL
        DO NOTHING;
        IF NOT FOUND THEN
            RETURN;
        END IF;
    END IF;
    IF p_payload IS NOT NULL AND p_payload <> '{}'::jsonb THEN
        INSERT INTO activity_payloads (company_id, entry_id, payload)
        VALUES (p_company, p_id, p_payload);
    END IF;
    IF current_user NOT IN ('recordant_app', 'recordant_worker') THEN
        PERFORM chain_new_entries();
    END IF;
END
$$;
