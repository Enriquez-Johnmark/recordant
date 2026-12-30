-- What AI read of an item in the Inbox (W14.2, D-262): the details it
-- proposes to whoever files it. A person takes each one or leaves it, and
-- what was proposed goes when the item leaves the Inbox.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

CREATE TABLE ai_readings (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    version_id varchar(26) NOT NULL,
    feature text NOT NULL CONSTRAINT ai_readings_feature_check CHECK (feature IN ('details')),
    state text NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting', 'ready', 'failed')),
    -- Why there is no answer, as `ai::Why` names it, or that none came.
    why text CONSTRAINT ai_readings_why_check CHECK (why IN (
        'off', 'closed', 'confidential', 'file', 'no_text', 'limit', 'refused', 'too_long', 'unusable', 'no_reply')),
    -- Each with the page it stands on, which was looked up there.
    found jsonb,
    -- Whether the whole text was sent.
    whole boolean,
    asked_by bigint NOT NULL REFERENCES users (id),
    asked_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, version_id, feature),
    CONSTRAINT ai_readings_of_a_version
        FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id) ON DELETE CASCADE,
    CONSTRAINT ai_readings_say_why CHECK ((state = 'failed') = (why IS NOT NULL)),
    CONSTRAINT ai_readings_say_what CHECK ((state = 'ready') = (found IS NOT NULL) AND (state = 'ready') = (whole IS NOT NULL))
);
ALTER TABLE ai_readings ENABLE ROW LEVEL SECURITY;
ALTER TABLE ai_readings FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON ai_readings TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

-- The app asks, and shows what the worker wrote down: it never writes what a
-- file says (D-211).
GRANT SELECT, INSERT (company_id, version_id, feature, asked_by), UPDATE (state, why, found, whole, asked_by, asked_at), DELETE
    ON ai_readings TO recordant_app;
GRANT SELECT, UPDATE (state, why, found, whole), DELETE ON ai_readings TO recordant_worker;
GRANT SELECT, DELETE ON ai_readings TO recordant_purge;
CREATE FUNCTION ai_readings_come_from_the_worker() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
BEGIN
    IF NEW.state <> 'waiting' AND current_user = 'recordant_app' THEN
        RAISE EXCEPTION 'what AI read is written down by the worker' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION ai_readings_come_from_the_worker() FROM PUBLIC;
CREATE TRIGGER ai_readings_by_the_worker BEFORE INSERT OR UPDATE ON ai_readings
    FOR EACH ROW EXECUTE FUNCTION ai_readings_come_from_the_worker();
CREATE TRIGGER ai_readings_read_only_while_leaving
    BEFORE INSERT OR UPDATE OR DELETE ON ai_readings
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- `why_not_ai` looks at whether a file can be read, for the app too now.
GRANT SELECT (company_id, version_id) ON readable_files TO recordant_app;

-- However an item leaves the Inbox, what was proposed for it goes.
CREATE FUNCTION ai_readings_leave_with_the_item() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
BEGIN
    DELETE FROM ai_readings r USING versions v
    WHERE r.company_id = NEW.company_id AND r.feature = 'details'
      AND v.company_id = r.company_id AND v.id = r.version_id AND v.document_id = NEW.id;
    RETURN NULL;
END
$$;
REVOKE ALL ON FUNCTION ai_readings_leave_with_the_item() FROM PUBLIC;
CREATE TRIGGER ai_readings_leave_the_inbox AFTER UPDATE OF status, put_aside_at ON documents
    FOR EACH ROW WHEN (OLD.status = 'inbox' AND (NEW.status <> 'inbox' OR NEW.put_aside_at IS NOT NULL))
    EXECUTE FUNCTION ai_readings_leave_with_the_item();

-- Everything of a company that left goes, this table too.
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
        'ai_readings', 'ai_calls', 'ai_months', 'mail_files', 'mail_messages', 'mail_senders', 'mail_addresses', 'share_link_openings', 'share_links', 'upload_links', 'webhook_events', 'webhooks', 'connections', 'support_access_folders', 'support_accesses', 'pack_parts', 'company_packs', 'disposal_items', 'disposals', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
        'fact_meanings', 'fact_sources', 'facts', 'record_checklists', 'checklist_types', 'checklists', 'document_links', 'document_relations', 'upload_attachments', 'import_files', 'imports', 'scan_parts', 'uploads', 'document_requests', 'derived_files', 'original_files',
        'version_states', 'approval_steps', 'approvals', 'versions', 'shared_files', 'documents', 'projects', 'contact_people', 'contacts',
        'link_types', 'sensitivity_folders', 'document_type_folders', 'document_type_fields', 'document_type_facts', 'document_type_steps', 'document_types',
        'outside_folders', 'outside_people', 'folder_grants', 'folders', 'invitations', 'memberships', 'roles', 'pages_read', 'search_counts',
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
        idle_minutes = NULL, sign_in_provider = NULL, sign_in_organisation = NULL, project_word = NULL, project_words = NULL, share_links = 'nobody', upload_links = false, ai = false,
        leaving_at = coalesce(c.leaving_at, now()), deleted_at = now(), deleted_counts = v_counts
    WHERE c.id = v_company;
END
$$;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
