-- Scan-to-email: files that a copier or a person sends to the company's own
-- address (W10.4, D-256).
-- The two indexes on uploads and versions are of rows that are not there yet,
-- so making them is one read of each table; no company uses Recordant yet.
-- squawk-ignore-file ban-drop-constraint, constraint-missing-not-valid, adding-field-with-default, prefer-bigint-over-int, require-concurrent-index-creation
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. The company's address: one that works at a time. Its word cannot be
--    guessed, and has no letter that is easily read as another, since people
--    type it on a copier.
CREATE TABLE mail_addresses (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    word text NOT NULL CHECK (word ~ '^scan-[a-hjkmnp-z2-9]{12}$'),
    made_by bigint NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    ended_at timestamptz,
    PRIMARY KEY (company_id, id)
);
CREATE UNIQUE INDEX mail_addresses_by_word ON mail_addresses (word);
CREATE UNIQUE INDEX mail_addresses_one_works ON mail_addresses (company_id) WHERE ended_at IS NULL;

-- 2. Who may send to it, and in whose Inbox what they send waits.
CREATE TABLE mail_senders (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    email text NOT NULL CHECK (email = lower(email) AND length(email) BETWEEN 3 AND 254 AND email ~ '^[^@[:space:]]+@[^@[:space:]]+$'),
    user_id bigint NOT NULL REFERENCES users (id),
    created_by bigint NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    -- As for the messages below.
    words tsvector NOT NULL GENERATED ALWAYS AS (words_of(email || ' ' || translate(email, '@._-+', '     '))) STORED,
    PRIMARY KEY (company_id, id),
    CONSTRAINT mail_senders_once_each UNIQUE (company_id, email)
);

-- 3. Each message, without a word of what it says. Its file waits in a bucket
--    of its own until what was in it is checked.
CREATE TABLE mail_messages (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    storage_key text NOT NULL CHECK (length(storage_key) BETWEEN 1 AND 300),
    -- Whom it says it is from. Empty when that cannot be read, and once
    -- nothing they sent is here any more.
    from_email text CHECK (length(from_email) BETWEEN 1 AND 254),
    -- Whether it is from there: what the mail service found (DMARC, or SPF or
    -- DKIM of the same domain).
    proven boolean NOT NULL,
    files integer NOT NULL CHECK (files >= 0),
    arrived_at timestamptz NOT NULL DEFAULT now(),
    state text NOT NULL CONSTRAINT mail_messages_state_check
        CHECK (state IN ('held', 'let_in', 'taken', 'nothing', 'removed')),
    -- Why it was held, or why there is nothing to take.
    why text CONSTRAINT mail_messages_why_check
        CHECK (why IN ('sender', 'unproven', 'person', 'no_file', 'too_many', 'gone')),
    -- In whose Inbox its files are.
    user_id bigint REFERENCES users (id),
    decided_by bigint REFERENCES users (id),
    decided_at timestamptz,
    -- When the admins were told that it is held.
    told_at timestamptz,
    -- For what the company holds about one person (W11.4), by the whole
    -- address and by the names in it.
    words tsvector NOT NULL GENERATED ALWAYS AS (words_of(coalesce(from_email || ' ' || translate(from_email, '@._-+', '     '), ''))) STORED,
    PRIMARY KEY (company_id, id),
    CONSTRAINT mail_messages_once_each UNIQUE (company_id, storage_key),
    CONSTRAINT mail_messages_are_held_for_a_reason
        CHECK (CASE state WHEN 'held' THEN why IN ('sender', 'unproven', 'person')
                          WHEN 'nothing' THEN why IN ('no_file', 'too_many', 'gone') ELSE true END),
    CONSTRAINT mail_messages_go_to_someone CHECK (state NOT IN ('let_in', 'taken') OR user_id IS NOT NULL),
    CONSTRAINT mail_messages_let_in_by_someone CHECK (state <> 'let_in' OR decided_by IS NOT NULL),
    CONSTRAINT mail_messages_decided_at_some_time CHECK (decided_by IS NULL OR decided_at IS NOT NULL)
);
CREATE INDEX mail_messages_by_file ON mail_messages (storage_key);
CREATE INDEX mail_messages_by_time ON mail_messages (company_id, arrived_at);
CREATE INDEX mail_messages_held ON mail_messages (company_id, arrived_at) WHERE state = 'held';

-- 4. Which file of its message an upload is, for the worker, which takes it
--    out when it checks it.
CREATE TABLE mail_files (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    upload_id varchar(26) NOT NULL,
    message_id varchar(26) NOT NULL,
    number integer NOT NULL CHECK (number >= 0),
    PRIMARY KEY (company_id, upload_id),
    CONSTRAINT mail_files_once_each UNIQUE (company_id, message_id, number),
    FOREIGN KEY (company_id, upload_id) REFERENCES uploads (company_id, id) ON DELETE CASCADE,
    FOREIGN KEY (company_id, message_id) REFERENCES mail_messages (company_id, id)
);

DO $$
DECLARE
    v_table text;
BEGIN
    FOREACH v_table IN ARRAY ARRAY['mail_addresses', 'mail_senders', 'mail_messages', 'mail_files'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', v_table);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', v_table);
        EXECUTE format('CREATE POLICY company_isolation ON %I TO recordant_app, recordant_worker, recordant_purge
                        USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id())', v_table);
        EXECUTE format('GRANT SELECT, DELETE ON %I TO recordant_purge', v_table);
    END LOOP;
END
$$;
GRANT SELECT, INSERT (company_id, id, word, made_by), UPDATE (ended_at) ON mail_addresses TO recordant_app;
GRANT SELECT, INSERT, DELETE ON mail_senders TO recordant_app;
GRANT SELECT, UPDATE (state, why, user_id, decided_by, decided_at, told_at, from_email) ON mail_messages TO recordant_app;
GRANT SELECT (company_id, email, user_id) ON mail_senders TO recordant_worker;
GRANT SELECT, INSERT (company_id, id, storage_key, from_email, proven, files, state, why, user_id), UPDATE (state, why) ON mail_messages TO recordant_worker;
GRANT SELECT, INSERT ON mail_files TO recordant_worker;
CREATE TRIGGER mail_addresses_read_only_while_leaving BEFORE INSERT ON mail_addresses
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();
CREATE TRIGGER mail_senders_read_only_while_leaving BEFORE INSERT ON mail_senders
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 5. In whose Inbox goes what `p_email` sends: none when nobody approved it,
--    or when that person does not work here now.
CREATE FUNCTION mail_goes_to(p_email text) RETURNS bigint
    LANGUAGE sql STABLE SET search_path = public
    AS $$
    SELECT s.user_id FROM mail_senders s
    JOIN memberships m ON m.company_id = s.company_id AND m.user_id = s.user_id AND m.deactivated_at IS NULL
    JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id AND r.abilities @> ARRAY['use']::text[]
    WHERE s.company_id = app_company_id() AND s.email = p_email
$$;
REVOKE ALL ON FUNCTION mail_goes_to(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mail_goes_to(text) TO recordant_app, recordant_worker;

-- A message goes to the Inbox when its sender is proven and approved, or when
-- an admin let it in, and in no other way. What was decided stays so.
CREATE FUNCTION mail_messages_only_go_on() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.state IN ('let_in', 'removed') OR NEW.decided_by IS NOT NULL
            OR NEW.state = 'taken' AND (NOT NEW.proven OR mail_goes_to(NEW.from_email) IS DISTINCT FROM NEW.user_id) THEN
            RAISE EXCEPTION 'mail goes to the Inbox when its sender is proven and approved'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW.state <> OLD.state AND NOT (OLD.state = 'held' AND NEW.state IN ('let_in', 'removed')
                                       OR OLD.state = 'let_in' AND NEW.state IN ('taken', 'nothing')) THEN
        RAISE EXCEPTION 'what was decided of a message stays so' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF OLD.state <> 'held'
        AND (NEW.user_id, NEW.decided_by, NEW.decided_at) IS DISTINCT FROM (OLD.user_id, OLD.decided_by, OLD.decided_at) THEN
        RAISE EXCEPTION 'who decided of a message stays so' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NEW.from_email IS NOT NULL AND NEW.from_email IS DISTINCT FROM OLD.from_email THEN
        RAISE EXCEPTION 'whom a message is from never changes' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION mail_messages_only_go_on() FROM PUBLIC;
CREATE TRIGGER mail_messages_go_on BEFORE INSERT OR UPDATE ON mail_messages
    FOR EACH ROW EXECUTE FUNCTION mail_messages_only_go_on();

-- 6. What the worker asks before it knows a company: whose an address is, and
--    which messages were read already.
GRANT SELECT (company_id, word, ended_at) ON mail_addresses TO recordant_lookup;
CREATE POLICY mail_address_lookup ON mail_addresses FOR SELECT TO recordant_lookup USING (true);
GRANT SELECT (company_id, id, storage_key, state) ON mail_messages TO recordant_lookup;
CREATE POLICY mail_message_lookup ON mail_messages FOR SELECT TO recordant_lookup USING (true);
GRANT CREATE ON SCHEMA public TO recordant_lookup;
SET LOCAL ROLE recordant_lookup;
CREATE FUNCTION company_of_mail_address(p_word text) RETURNS varchar(26)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT a.company_id FROM mail_addresses a
    JOIN companies c ON c.id = a.company_id
    WHERE a.word = p_word AND a.ended_at IS NULL AND c.status = 'active' AND c.leaving_at IS NULL
$$;
CREATE FUNCTION mail_read_already(p_storage_key text) RETURNS TABLE (company_id varchar(26), id varchar(26), state text)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT m.company_id, m.id, m.state FROM mail_messages m WHERE m.storage_key = p_storage_key
$$;
REVOKE ALL ON FUNCTION company_of_mail_address(text), mail_read_already(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION company_of_mail_address(text), mail_read_already(text) TO recordant_worker;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

-- 7. What arrives by email says so; sent_from is the message, by its id. The
--    worker makes these uploads, and no others.
ALTER TABLE uploads
    DROP CONSTRAINT uploads_channel_check,
    ADD CONSTRAINT uploads_channel_check
        CHECK (channel IN ('person', 'template', 'import', 'connection', 'portal', 'link', 'email')) NOT VALID;
CREATE INDEX uploads_by_email ON uploads (company_id, sent_from) WHERE channel = 'email';
ALTER TABLE versions
    DROP CONSTRAINT versions_channel_check,
    ADD CONSTRAINT versions_channel_check
        CHECK (channel IN ('person', 'template', 'import', 'connection', 'portal', 'link', 'email')) NOT VALID;
CREATE INDEX versions_by_email ON versions (company_id, sent_from) WHERE channel = 'email';
GRANT INSERT (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, channel, sent_from, created_at)
    ON uploads TO recordant_worker;
CREATE POLICY only_what_came_by_email ON uploads AS RESTRICTIVE FOR INSERT TO recordant_worker
    WITH CHECK (channel = 'email' AND status = 'quarantined');

CREATE FUNCTION uploads_come_from_their_mail() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM mail_messages m
                   WHERE m.company_id = NEW.company_id AND m.id = NEW.sent_from
                     AND m.state = 'taken' AND m.user_id = NEW.user_id) THEN
        RAISE EXCEPTION 'nothing comes from a message that is not let in'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION uploads_come_from_their_mail() FROM PUBLIC;
CREATE TRIGGER uploads_from_their_mail BEFORE INSERT ON uploads
    FOR EACH ROW WHEN (NEW.channel = 'email') EXECUTE FUNCTION uploads_come_from_their_mail();

-- 8. Everything of a company that left goes, these tables too.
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
        'mail_files', 'mail_messages', 'mail_senders', 'mail_addresses', 'share_link_openings', 'share_links', 'upload_links', 'webhook_events', 'webhooks', 'connections', 'support_access_folders', 'support_accesses', 'pack_parts', 'company_packs', 'disposal_items', 'disposals', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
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
