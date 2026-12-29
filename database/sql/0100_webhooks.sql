-- What other software is told of, at an address of its own (W15.2, D-241).
-- A status of HTTP, a Version's number and a count of tries stay small.
-- squawk-ignore-file prefer-bigint-over-int
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. The address of a connection, and which events go there. One for each
--    connection, in whose maker's name it is told.
CREATE TABLE webhooks (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    connection_id varchar(26) NOT NULL,
    url text NOT NULL CHECK (url ~ '^https?://[^[:space:]]+$' AND length(url) <= 500),
    events text[] NOT NULL CONSTRAINT webhooks_events_are_known
        CHECK (cardinality(events) > 0 AND events <@ ARRAY[
            'document.filed', 'document.changed', 'document.moved', 'document.trashed', 'document.restored', 'document.deleted',
            'version.added', 'version.official', 'version.withdrawn',
            'contact.added', 'contact.changed', 'contact.deleted', 'contact.restored',
            'project.added', 'project.changed', 'project.deleted', 'project.restored']::text[]),
    -- What signs each message, encrypted with the web server's own key.
    secret text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    -- What came back the last time: a status of HTTP, or 0 for no answer.
    answered_at timestamptz,
    answered integer CHECK (answered BETWEEN 0 AND 999),
    -- Since when nothing got through, and when we gave up on the address.
    failing_since timestamptz,
    stopped_at timestamptz,
    PRIMARY KEY (company_id, connection_id),
    CONSTRAINT webhooks_connection
        FOREIGN KEY (company_id, connection_id) REFERENCES connections (company_id, id) ON DELETE CASCADE
);

-- 2. What waits to be told, written with the change itself, so that neither
--    can be without the other. An id, never a name or a word: whether the
--    connection's maker may know of it is asked when it is sent.
CREATE TABLE webhook_events (
    company_id varchar(26) NOT NULL,
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    connection_id varchar(26) NOT NULL,
    kind text NOT NULL CHECK (length(kind) <= 40),
    -- The Document, Contact or Project. No reference: it may be gone, and
    -- that is what is told.
    subject_id varchar(26) NOT NULL CHECK (length(subject_id) = 26),
    -- Which Version of the Document.
    number integer CHECK (number > 0),
    -- Where a Document was that is deleted for good.
    folder_id varchar(26),
    created_at timestamptz NOT NULL DEFAULT now(),
    tries integer NOT NULL DEFAULT 0,
    next_at timestamptz NOT NULL DEFAULT now(),
    sent_at timestamptz,
    gave_up_at timestamptz,
    PRIMARY KEY (company_id, id),
    CONSTRAINT webhook_events_webhook
        FOREIGN KEY (company_id, connection_id) REFERENCES webhooks (company_id, connection_id) ON DELETE CASCADE,
    CONSTRAINT webhook_events_end_once CHECK (sent_at IS NULL OR gave_up_at IS NULL)
);
CREATE INDEX webhook_events_waiting ON webhook_events (company_id, connection_id, next_at)
    WHERE sent_at IS NULL AND gave_up_at IS NULL;
CREATE INDEX webhook_events_by_age ON webhook_events (company_id, created_at);

ALTER TABLE webhooks ENABLE ROW LEVEL SECURITY;
ALTER TABLE webhooks FORCE ROW LEVEL SECURITY;
ALTER TABLE webhook_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE webhook_events FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON webhooks TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
CREATE POLICY company_isolation ON webhook_events TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT, DELETE, INSERT (company_id, connection_id, url, events, secret),
      UPDATE (url, events, secret, updated_at, answered_at, answered, failing_since, stopped_at)
    ON webhooks TO recordant_app;
GRANT SELECT, DELETE, INSERT (company_id, id, connection_id, kind, subject_id, number, folder_id),
      UPDATE (tries, next_at, sent_at, gave_up_at)
    ON webhook_events TO recordant_app;
GRANT SELECT, DELETE ON webhooks, webhook_events TO recordant_purge;
-- The worker files Documents and adds Versions, and so writes what waits. It
-- learns neither the address nor the secret, and sends nothing.
GRANT SELECT (company_id, connection_id, events, stopped_at) ON webhooks TO recordant_worker;
GRANT INSERT (company_id, id, connection_id, kind, subject_id, number, folder_id) ON webhook_events TO recordant_worker;

-- A company that is leaving sets no new address. What it reads is still told.
CREATE TRIGGER webhooks_read_only_while_leaving BEFORE INSERT ON webhooks
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 3. The companies where something waits to be sent now, and nothing of what.
GRANT SELECT (company_id, next_at, sent_at, gave_up_at) ON webhook_events TO recordant_console;
CREATE POLICY console_counts ON webhook_events FOR SELECT TO recordant_console USING (true);
CREATE INDEX webhook_events_due ON webhook_events (next_at) WHERE sent_at IS NULL AND gave_up_at IS NULL;
GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;
CREATE FUNCTION companies_with_webhooks_due() RETURNS SETOF varchar(26)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT DISTINCT e.company_id FROM webhook_events e
    WHERE e.sent_at IS NULL AND e.gave_up_at IS NULL AND e.next_at <= now()
$$;
REVOKE ALL ON FUNCTION companies_with_webhooks_due() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION companies_with_webhooks_due() TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;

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
        'webhook_events', 'webhooks', 'connections', 'support_access_folders', 'support_accesses', 'pack_parts', 'company_packs', 'disposal_items', 'disposals', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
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
