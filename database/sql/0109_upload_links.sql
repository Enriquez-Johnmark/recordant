-- Links through which someone without an account sends files, once (W12.3,
-- D-254).
-- The two indexes on uploads and versions are of rows that are not there yet,
-- so making them is one read of each table; no company uses Recordant yet.
-- squawk-ignore-file ban-drop-constraint, constraint-missing-not-valid, adding-field-with-default, prefer-bigint-over-int, require-concurrent-index-creation
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. Whether people may make them, which a company's admins say. Not, until
--    they do.
ALTER TABLE companies ADD COLUMN upload_links boolean NOT NULL DEFAULT false;
GRANT UPDATE (upload_links) ON companies TO recordant_app, recordant_purge;
DROP TRIGGER companies_read_only_while_leaving ON companies;
CREATE TRIGGER companies_read_only_while_leaving
    BEFORE UPDATE OF idle_minutes, fingerprint_emails, share_links, upload_links, project_word, project_words ON companies
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 2. A link works in the name of whoever made it, in whose Inbox the files
--    arrive. Of its token, and of the number made up for the browser that
--    took it, only hashes are kept. What it asks for goes when it ends. Whom
--    it is for stays while something they sent is here, as the record of who
--    did, and goes after that.
CREATE TABLE upload_links (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    user_id bigint NOT NULL REFERENCES users (id),
    for_whom text CHECK (for_whom = btrim(for_whom) AND length(for_whom) BETWEEN 1 AND 100),
    needed text CONSTRAINT upload_links_needed_is_tidy CHECK (text_is_tidy(needed, 200)),
    token_hash text NOT NULL CHECK (token_hash ~ '^[0-9a-f]{64}$'),
    most_files integer NOT NULL CHECK (most_files BETWEEN 1 AND 20),
    -- Of each file.
    most_bytes bigint NOT NULL CHECK (most_bytes BETWEEN 1 AND 1073741824),
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    -- When its first file was begun, and by which browser.
    taken_at timestamptz,
    taken_by text CHECK (taken_by ~ '^[0-9a-f]{64}$'),
    ended_at timestamptz,
    -- None when whoever used it was done, or it ran out.
    ended_by bigint REFERENCES users (id),
    -- For what the company holds about one person (W11.4).
    words tsvector NOT NULL GENERATED ALWAYS AS (words_of(coalesce(for_whom, '') || ' ' || coalesce(needed, ''))) STORED,
    PRIMARY KEY (company_id, id),
    CONSTRAINT upload_links_last_thirty_days_at_most
        CHECK (expires_at > created_at AND expires_at <= created_at + interval '30 days'),
    CONSTRAINT upload_links_are_taken_by_a_browser CHECK ((taken_at IS NULL) = (taken_by IS NULL)),
    CONSTRAINT upload_links_say_what_they_are_for
        CHECK ((needed IS NULL) = (ended_at IS NOT NULL) AND (for_whom IS NOT NULL OR ended_at IS NOT NULL)),
    CONSTRAINT upload_links_ended_by_someone_ended CHECK (ended_by IS NULL OR ended_at IS NOT NULL)
);
CREATE UNIQUE INDEX upload_links_by_token ON upload_links (token_hash);
CREATE INDEX upload_links_by_maker ON upload_links (company_id, user_id, created_at);

ALTER TABLE upload_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE upload_links FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON upload_links TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, DELETE ON upload_links TO recordant_purge;
GRANT SELECT, INSERT (company_id, id, user_id, for_whom, needed, token_hash, most_files, most_bytes, created_at, expires_at),
      UPDATE (taken_at, taken_by, ended_at, ended_by, for_whom, needed) ON upload_links TO recordant_app;
CREATE TRIGGER upload_links_read_only_while_leaving BEFORE INSERT ON upload_links
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- One browser takes it, once; and once it ended, all that can change is that
-- the name goes.
CREATE FUNCTION upload_links_only_go_on() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF OLD.taken_at IS NOT NULL
        AND (NEW.taken_at, NEW.taken_by) IS DISTINCT FROM (OLD.taken_at, OLD.taken_by) THEN
        RAISE EXCEPTION 'an upload link is taken once' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF OLD.ended_at IS NOT NULL
        AND ((NEW.ended_at, NEW.ended_by, NEW.taken_at) IS DISTINCT FROM (OLD.ended_at, OLD.ended_by, OLD.taken_at)
             OR NEW.for_whom IS NOT NULL AND NEW.for_whom IS DISTINCT FROM OLD.for_whom) THEN
        RAISE EXCEPTION 'an upload link that ended stays so' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NEW.for_whom IS NOT NULL AND NEW.for_whom IS DISTINCT FROM OLD.for_whom THEN
        RAISE EXCEPTION 'whom an upload link is for never changes' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION upload_links_only_go_on() FROM PUBLIC;
CREATE TRIGGER upload_links_go_on BEFORE UPDATE ON upload_links
    FOR EACH ROW EXECUTE FUNCTION upload_links_only_go_on();

-- 3. How it stands with a link, for those who see it in a list and for whoever
--    opens it alike. Once taken it works for a day at most.
CREATE FUNCTION upload_link_state(p_link varchar(26)) RETURNS text
    LANGUAGE sql STABLE SET search_path = public
    AS $$
    SELECT CASE
        WHEN k.ended_at IS NOT NULL THEN 'ended'
        WHEN k.taken_at <= now() - interval '1 day' THEN 'ended'
        WHEN k.expires_at <= now() THEN 'expired'
        WHEN c.upload_links AND c.status = 'active' AND c.leaving_at IS NULL
             AND EXISTS (SELECT 1 FROM memberships m
                         JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
                         WHERE m.company_id = k.company_id AND m.user_id = k.user_id AND m.deactivated_at IS NULL
                           AND r.abilities @> ARRAY['use']::text[]) THEN 'works'
        ELSE 'stopped' END
    FROM upload_links k
    JOIN companies c ON c.id = k.company_id
    WHERE k.company_id = app_company_id() AND k.id = p_link
$$;
REVOKE ALL ON FUNCTION upload_link_state(varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION upload_link_state(varchar) TO recordant_app;

-- 4. Which company a link is of, before any company is known. Whether it
--    still works is asked in the company, every time.
GRANT SELECT (company_id, id, token_hash, expires_at, ended_at) ON upload_links TO recordant_lookup;
CREATE POLICY upload_link_lookup ON upload_links FOR SELECT TO recordant_lookup USING (true);
GRANT CREATE ON SCHEMA public TO recordant_lookup;
SET LOCAL ROLE recordant_lookup;
CREATE FUNCTION upload_link_of_token(p_token_hash text) RETURNS TABLE (company_id varchar(26), id varchar(26))
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT k.company_id, k.id FROM upload_links k
    JOIN companies c ON c.id = k.company_id
    WHERE k.token_hash = p_token_hash AND k.ended_at IS NULL AND k.expires_at > now() AND c.status = 'active'
$$;
REVOKE ALL ON FUNCTION upload_link_of_token(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION upload_link_of_token(text) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

-- 5. What arrives through one says so; sent_from is the link, by its id.
ALTER TABLE uploads
    DROP CONSTRAINT uploads_channel_check,
    ADD CONSTRAINT uploads_channel_check
        CHECK (channel IN ('person', 'template', 'import', 'connection', 'portal', 'link')) NOT VALID;
CREATE INDEX uploads_by_link ON uploads (company_id, sent_from) WHERE channel = 'link';
ALTER TABLE versions
    DROP CONSTRAINT versions_channel_check,
    ADD CONSTRAINT versions_channel_check
        CHECK (channel IN ('person', 'template', 'import', 'connection', 'portal', 'link')) NOT VALID;
CREATE INDEX versions_by_link ON versions (company_id, sent_from) WHERE channel = 'link';

-- The limits of a link hold here too, two files at once included. What a scan
-- is split into (0106) was sent before, and is not counted.
CREATE FUNCTION uploads_keep_to_their_link() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
DECLARE
    v_link upload_links;
BEGIN
    SELECT * INTO v_link FROM upload_links k
    WHERE k.company_id = NEW.company_id AND k.id = NEW.sent_from
    FOR UPDATE;
    IF NOT FOUND OR v_link.taken_at IS NULL OR upload_link_state(v_link.id) <> 'works'
        OR NEW.user_id <> v_link.user_id THEN
        RAISE EXCEPTION 'nothing is sent through a link that does not work'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NEW.size_bytes > v_link.most_bytes
        OR (SELECT count(*) FROM uploads u
            WHERE u.company_id = NEW.company_id AND u.channel = 'link' AND u.sent_from = NEW.sent_from
              AND NOT EXISTS (SELECT 1 FROM scan_parts p
                              WHERE p.company_id = u.company_id AND p.upload_id = u.id)) >= v_link.most_files THEN
        RAISE EXCEPTION 'more than the upload link takes'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION uploads_keep_to_their_link() FROM PUBLIC;
CREATE TRIGGER uploads_within_their_link BEFORE INSERT ON uploads
    FOR EACH ROW WHEN (NEW.channel = 'link' AND NEW.status = 'uploading')
    EXECUTE FUNCTION uploads_keep_to_their_link();

-- 6. Everything of a company that left goes, this table too.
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
        'share_link_openings', 'share_links', 'upload_links', 'webhook_events', 'webhooks', 'connections', 'support_access_folders', 'support_accesses', 'pack_parts', 'company_packs', 'disposal_items', 'disposals', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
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
        idle_minutes = NULL, sign_in_provider = NULL, sign_in_organisation = NULL, project_word = NULL, project_words = NULL, share_links = 'nobody', upload_links = false,
        leaving_at = coalesce(c.leaving_at, now()), deleted_at = now(), deleted_counts = v_counts
    WHERE c.id = v_company;
END
$$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
