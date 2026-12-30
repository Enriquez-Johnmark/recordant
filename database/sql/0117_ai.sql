-- Asking AI (W14.1, D-259): whether a company lets us, what may be sent, and
-- what it cost.
--
-- squawk-ignore-file adding-field-with-default, constraint-missing-not-valid
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. The company's switch, off until an admin turns it on.
ALTER TABLE companies ADD COLUMN ai boolean NOT NULL DEFAULT false;
GRANT UPDATE (ai) ON companies TO recordant_app, recordant_purge;
GRANT SELECT (ai, status, leaving_at) ON companies TO recordant_worker;
DROP TRIGGER companies_read_only_while_leaving ON companies;
CREATE TRIGGER companies_read_only_while_leaving
    BEFORE UPDATE OF idle_minutes, fingerprint_emails, share_links, upload_links, ai, project_word, project_words ON companies
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 2. What a company used in a month, as the calendar in Manila has it, in
--    billionths of a US dollar. What a request may cost at most is added
--    before it is sent, and what it cost takes its place afterwards, so that
--    the limit holds however many are under way.
CREATE TABLE ai_months (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    month date NOT NULL CHECK (extract(day FROM month) = 1),
    nanos bigint NOT NULL DEFAULT 0 CHECK (nanos >= 0),
    -- When a request was not sent because of the limit, and when the admins
    -- were told.
    reached_at timestamptz,
    told_at timestamptz,
    PRIMARY KEY (company_id, month),
    CONSTRAINT ai_months_told_of_the_limit CHECK (told_at IS NULL OR reached_at IS NOT NULL)
);

-- 3. Each request, without a word of what was sent or answered.
CREATE TABLE ai_calls (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    -- Whose pages are sent, and who asked. The numbers stay when the Version
    -- is deleted.
    version_id varchar(26),
    asked_by bigint NOT NULL REFERENCES users (id),
    feature text NOT NULL CONSTRAINT ai_calls_feature_check CHECK (feature IN ('details', 'facts')),
    month date NOT NULL,
    sent_at timestamptz NOT NULL DEFAULT now(),
    -- `sent` until there is an answer; `stopped` by the limit, so nothing
    -- went out; `failed` when it was turned away; `unsure` when nobody can
    -- say whether it was charged, and then it counts in full.
    state text NOT NULL DEFAULT 'sent' CHECK (state IN ('sent', 'answered', 'stopped', 'failed', 'unsure')),
    nanos bigint NOT NULL DEFAULT 0 CHECK (nanos >= 0),
    input_tokens bigint CHECK (input_tokens >= 0),
    output_tokens bigint CHECK (output_tokens >= 0),
    PRIMARY KEY (company_id, id),
    CONSTRAINT ai_calls_of_a_version
        FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id) ON DELETE SET NULL (version_id),
    CONSTRAINT ai_calls_say_what_was_used
        CHECK (state <> 'answered' OR (input_tokens IS NOT NULL AND output_tokens IS NOT NULL)),
    CONSTRAINT ai_calls_cost_nothing_unsent CHECK (state NOT IN ('stopped', 'failed') OR nanos = 0)
);
CREATE INDEX ai_calls_by_month ON ai_calls (company_id, month);
CREATE INDEX ai_calls_by_version ON ai_calls (company_id, version_id) WHERE version_id IS NOT NULL;

ALTER TABLE ai_months ENABLE ROW LEVEL SECURITY;
ALTER TABLE ai_months FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON ai_months TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
ALTER TABLE ai_calls ENABLE ROW LEVEL SECURITY;
ALTER TABLE ai_calls FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON ai_calls TO recordant_app, recordant_worker, recordant_purge, recordant_search
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

-- The app shows the numbers, and never whose pages they were: the Activity
-- log says that, to whoever may know.
GRANT SELECT, UPDATE (told_at) ON ai_months TO recordant_app;
GRANT SELECT (company_id, feature, month, sent_at, state, nanos, input_tokens, output_tokens) ON ai_calls TO recordant_app;
GRANT SELECT, INSERT (company_id, month, nanos), UPDATE (nanos, reached_at) ON ai_months TO recordant_worker;
GRANT SELECT, INSERT (company_id, id, version_id, asked_by, feature, month), UPDATE (state, nanos, input_tokens, output_tokens)
    ON ai_calls TO recordant_worker;
GRANT SELECT, DELETE ON ai_months, ai_calls TO recordant_purge;
GRANT SELECT (company_id, id, version_id, state, sent_at) ON ai_calls TO recordant_search;

-- 4. Why the pages of `p_version` are not sent for `p_user`; null when they
--    may be. Asked in the transaction that sends them, whoever asked before.
--    Someone who works here can open what the Folder check gives them, and in
--    the Inbox what is theirs or what they review. Nothing of a Confidential
--    folder is sent, for anyone.
GRANT SELECT (put_aside_at) ON documents TO recordant_worker;
CREATE FUNCTION why_not_ai(p_version varchar(26), p_user bigint) RETURNS text
    LANGUAGE sql STABLE SET search_path = public
    AS $$
    SELECT CASE
        WHEN NOT EXISTS (
            SELECT 1 FROM companies c
            WHERE c.id = app_company_id() AND c.ai AND c.status = 'active' AND c.leaving_at IS NULL)
            THEN 'off'
        WHEN NOT EXISTS (
            SELECT 1 FROM versions v
            JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id AND s.trashed_at IS NULL
            JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id AND d.trashed_at IS NULL
            JOIN memberships m ON m.company_id = v.company_id AND m.user_id = p_user AND m.deactivated_at IS NULL
            JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id AND 'use' = ANY (r.abilities)
            LEFT JOIN folder_access(p_user) a ON a.folder_id = d.folder_id
            WHERE v.id = p_version
              AND CASE
                  WHEN d.status = 'inbox' THEN
                      d.put_aside_at IS NULL AND (d.created_by = p_user OR 'inbox_review' = ANY (r.abilities))
                  ELSE a.level_rank >= 2 OR (a.level_rank = 1 AND s.state = 'official')
              END)
            THEN 'closed'
        WHEN EXISTS (
            SELECT 1 FROM versions v
            JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
            JOIN folders f ON f.company_id = d.company_id AND f.id = d.folder_id
            WHERE v.id = p_version AND f.confidential)
            THEN 'confidential'
        WHEN NOT EXISTS (
            SELECT 1 FROM readable_files o
            WHERE o.version_id = p_version AND file_is_sound(o.company_id, o.version_id)
              AND virus_in_file(o.company_id, o.version_id) IS NULL)
            THEN 'file'
        WHEN NOT EXISTS (
            SELECT 1 FROM version_texts t
            WHERE t.version_id = p_version AND t.state = 'read' AND t.pages_done > 0)
            THEN 'no_text'
    END
$$;
REVOKE ALL ON FUNCTION why_not_ai(varchar, bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION why_not_ai(varchar, bigint) TO recordant_app, recordant_worker;

CREATE FUNCTION ai_calls_only_when_allowed() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
DECLARE
    v_why text := why_not_ai(NEW.version_id, NEW.asked_by);
BEGIN
    IF v_why IS NOT NULL THEN
        RAISE EXCEPTION 'these pages are not sent to AI: %', v_why USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION ai_calls_only_when_allowed() FROM PUBLIC;
CREATE TRIGGER ai_calls_when_allowed BEFORE INSERT ON ai_calls
    FOR EACH ROW EXECUTE FUNCTION ai_calls_only_when_allowed();

-- 5. The pages of the Version a request is for, in the transaction that wrote
--    the request down and in no other: so nobody gets the text without what is
--    asked above, and the worker still reads no page of `page_texts` itself.
GRANT CREATE ON SCHEMA public TO recordant_search;
SET LOCAL ROLE recordant_search;
CREATE FUNCTION pages_for_ai(p_call varchar(26)) RETURNS TABLE (page integer, body text)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT p.page, p.body
    FROM ai_calls a
    JOIN page_texts p ON p.company_id = a.company_id AND p.version_id = a.version_id
    WHERE a.company_id = app_company_id() AND a.id = p_call AND a.state = 'sent' AND a.sent_at = now()
    ORDER BY p.page
$$;
REVOKE ALL ON FUNCTION pages_for_ai(varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION pages_for_ai(varchar) TO recordant_worker;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_search;

-- 6. Requests wait in a queue of their own (as 0101), so that a slow answer
--    holds up nothing else.
ALTER POLICY own_queue ON jobs
    USING (queue::text IN ('scan', 'scan-later', 'read', 'read-later', 'pictures', 'pictures-later', 'ai'))
    WITH CHECK (queue::text IN ('scan', 'scan-later', 'read', 'read-later', 'pictures', 'pictures-later', 'ai'));
ALTER POLICY own_queue ON failed_jobs
    USING (queue::text IN ('scan', 'scan-later', 'read', 'read-later', 'pictures', 'pictures-later', 'ai'))
    WITH CHECK (queue::text IN ('scan', 'scan-later', 'read', 'read-later', 'pictures', 'pictures-later', 'ai'));

-- 7. Everything of a company that left goes, these tables too.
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
        'ai_calls', 'ai_months', 'mail_files', 'mail_messages', 'mail_senders', 'mail_addresses', 'share_link_openings', 'share_links', 'upload_links', 'webhook_events', 'webhooks', 'connections', 'support_access_folders', 'support_accesses', 'pack_parts', 'company_packs', 'disposal_items', 'disposals', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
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
