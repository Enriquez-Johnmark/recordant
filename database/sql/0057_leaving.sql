-- When a company leaves (W7.3, D-083, D-200): from the end of its contract
-- its records are read-only for 30 days, and then all of them are deleted.
-- Its row stays, with its name and these dates: our record that we did it.
--
-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint, ban-drop-function
-- The checks are on companies, alerts and deletions_due, which are small, and
-- the function dropped is made again here with two more columns.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

ALTER TABLE companies
    ADD COLUMN leaving_at timestamptz,
    ADD COLUMN deleted_at timestamptz,
    -- How much there was, for the certificate.
    ADD COLUMN deleted_counts jsonb,
    ADD CONSTRAINT companies_leave_before_they_are_deleted
        CHECK (deleted_at IS NULL OR leaving_at IS NOT NULL),
    ADD CONSTRAINT companies_deleted_stay_closed
        CHECK (deleted_at IS NULL OR status = 'suspended'),
    ADD CONSTRAINT companies_deleted_counts_check
        CHECK ((deleted_at IS NULL) = (deleted_counts IS NULL));

-- 1. The staff console: the end of the contract, and taking it back.
GRANT SELECT (leaving_at, deleted_at), UPDATE (leaving_at) ON companies TO recordant_console;
GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;

DROP FUNCTION console_companies();
CREATE FUNCTION console_companies()
    RETURNS TABLE (id varchar(26), name text, legal_name text, tin text, status text,
                   suspended_at timestamptz, created_at timestamptz,
                   members bigint, stored_bytes bigint, leaving_at timestamptz, deleted_at timestamptz)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT c.id, c.name, c.legal_name, c.tin, c.status, c.suspended_at, c.created_at,
           (SELECT count(*) FROM memberships m WHERE m.company_id = c.id AND m.deactivated_at IS NULL),
           (SELECT coalesce(sum(o.size_bytes), 0)::bigint FROM original_files o WHERE o.company_id = c.id),
           c.leaving_at, c.deleted_at
    FROM companies c
    ORDER BY lower(c.name), c.id
$$;
REVOKE ALL ON FUNCTION console_companies() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION console_companies() TO recordant_app;

-- A company whose records are deleted has nothing to come back to.
CREATE OR REPLACE FUNCTION console_set_company_status(p_id varchar(26), p_status text) RETURNS boolean
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    UPDATE companies c
    SET status = p_status,
        suspended_at = CASE WHEN p_status = 'suspended' THEN coalesce(c.suspended_at, now()) END,
        updated_at = now()
    WHERE c.id = p_id AND c.deleted_at IS NULL;
    RETURN FOUND;
END
$$;

-- The contract ends at `p_at`, or with none it does not. An end that is
-- there already keeps its day.
CREATE FUNCTION console_set_leaving(p_id varchar(26), p_at timestamptz) RETURNS boolean
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    UPDATE companies c
    SET leaving_at = CASE WHEN p_at IS NOT NULL THEN coalesce(c.leaving_at, p_at) END,
        updated_at = now()
    WHERE c.id = p_id AND c.deleted_at IS NULL;
    RETURN FOUND;
END
$$;
REVOKE ALL ON FUNCTION console_set_leaving(varchar, timestamptz) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION console_set_leaving(varchar, timestamptz) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;

-- 2. Read-only. For the web app: files that had arrived are still checked by
--    the worker, and finishing a restore deletes again what was deleted.
--    Who may sign in can still change, and every view and download is logged.
--    Not PostgreSQL's own code for a read-only transaction: the framework
--    takes that one for a lost connection.
CREATE FUNCTION refuse_while_leaving() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    -- Nested, so that no other role needs to read the company for this.
    IF current_user = 'recordant_app' AND current_setting('app.restoring', true) IS DISTINCT FROM 'on' THEN
        IF EXISTS (SELECT 1 FROM companies c WHERE c.id = app_company_id() AND c.leaving_at IS NOT NULL) THEN
            RAISE EXCEPTION 'the company is leaving, and its records are read-only'
                USING ERRCODE = 'insufficient_privilege';
        END IF;
    END IF;
    RETURN NULL;
END
$$;
DO $$
DECLARE
    v_table text;
BEGIN
    FOREACH v_table IN ARRAY ARRAY[
        'contact_people', 'contacts', 'derived_files', 'document_links', 'document_relations',
        'document_type_fields', 'document_type_folders', 'document_types', 'documents', 'folder_grants', 'folders',
        'link_types', 'original_files', 'projects', 'roles', 'saved_filters', 'sensitivity_folders',
        'upload_attachments', 'version_states', 'versions'
    ] LOOP
        EXECUTE format('CREATE TRIGGER %I BEFORE INSERT OR UPDATE OR DELETE ON %I
                        FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving()',
                       v_table || '_read_only_while_leaving', v_table);
    END LOOP;
END
$$;
-- What has arrived may still be told of, let go or removed.
CREATE TRIGGER uploads_read_only_while_leaving BEFORE INSERT ON uploads
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();
CREATE TRIGGER companies_read_only_while_leaving
    BEFORE UPDATE OF idle_minutes, project_word, project_words ON companies
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();
REVOKE ALL ON FUNCTION refuse_while_leaving() FROM PUBLIC;

-- 3. The ledger outside the database has the company too (W7.4, D-199).
ALTER TABLE deletions_due DROP CONSTRAINT deletions_due_kind_check;
ALTER TABLE deletions_due ADD CONSTRAINT deletions_due_kind_check
    CHECK (kind IN ('document', 'version', 'company'));
CREATE OR REPLACE FUNCTION deletion_is_kept() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
DECLARE
    v_items text[] := CASE TG_TABLE_NAME
        WHEN 'versions' THEN ARRAY[OLD.id, to_jsonb(OLD) ->> 'document_id', OLD.company_id]
        ELSE ARRAY[OLD.id, OLD.company_id] END;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM deletions_due d
                   WHERE d.company_id = OLD.company_id AND d.item_id = ANY (v_items)) THEN
        RAISE EXCEPTION 'a permanent delete is kept outside the database too'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN OLD;
END
$$;

-- 4. Whose only company this is. Their accounts are emptied with it. None is
--    our own staff's: those are in no company.
GRANT CREATE ON SCHEMA public TO recordant_lookup;
SET LOCAL ROLE recordant_lookup;
CREATE FUNCTION people_of_this_company_alone() RETURNS TABLE (user_id bigint)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT m.user_id FROM memberships m
    WHERE m.company_id = app_company_id()
      AND NOT EXISTS (SELECT 1 FROM memberships o WHERE o.user_id = m.user_id AND o.company_id <> app_company_id())
    ORDER BY m.user_id
$$;
REVOKE ALL ON FUNCTION people_of_this_company_alone() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION people_of_this_company_alone() TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

-- 5. Deleting all of it. The purge role may already delete from most tables.
CREATE OR REPLACE FUNCTION keep_the_preset_roles() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.preset IS NOT NULL AND current_user <> 'recordant_purge' THEN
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
GRANT SELECT, DELETE ON fixity_checks, fixity_notices, invitations, memberships, roles, shared_files TO recordant_purge;
CREATE POLICY company_exit ON fixity_checks TO recordant_purge USING (company_id = app_company_id());
CREATE POLICY company_exit ON fixity_notices TO recordant_purge USING (company_id = app_company_id());
GRANT SELECT (id, leaving_at, deleted_at),
      UPDATE (tin, slug, status, suspended_at, updated_at, idle_minutes, project_word, project_words,
              leaving_at, deleted_at, deleted_counts)
    ON companies TO recordant_purge;

GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;
CREATE FUNCTION delete_this_company() RETURNS void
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
        'folder_grants', 'folders', 'invitations', 'memberships', 'roles'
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
REVOKE ALL ON FUNCTION delete_this_company() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION delete_this_company() TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;

ALTER TABLE alerts DROP CONSTRAINT alerts_kind_check;
ALTER TABLE alerts ADD CONSTRAINT alerts_kind_check
    CHECK (kind IN ('files_wait', 'scanner_silent', 'signatures_old', 'file_changed', 'checks_late',
                    'log_changed', 'log_unchecked', 'security_log_waits', 'deletion_waits', 'company_overdue'));
