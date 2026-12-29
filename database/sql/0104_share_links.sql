-- Links that let someone without an account see one Official Version of a
-- Document (W12.1, D-248).
-- squawk-ignore-file ban-drop-constraint, constraint-missing-not-valid, adding-field-with-default, prefer-bigint-over-int
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. Who may make them, which a company's admins say. Nobody, until they do.
ALTER TABLE companies
    ADD COLUMN share_links text NOT NULL DEFAULT 'nobody',
    ADD CONSTRAINT companies_share_links_are_for_someone CHECK (share_links IN ('nobody', 'manage', 'contribute'));
GRANT UPDATE (share_links) ON companies TO recordant_app, recordant_purge;
DROP TRIGGER companies_read_only_while_leaving ON companies;
CREATE TRIGGER companies_read_only_while_leaving
    BEFORE UPDATE OF idle_minutes, fingerprint_emails, share_links, project_word, project_words ON companies
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 2. A link works in the name of whoever made it. Of its token and its
--    password only hashes are kept. Whom it is for goes when it ends: the
--    Activity log has it, where it can be erased.
CREATE TABLE share_links (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    version_id varchar(26) NOT NULL,
    user_id bigint NOT NULL REFERENCES users (id),
    for_whom text CHECK (for_whom = btrim(for_whom) AND length(for_whom) BETWEEN 1 AND 100),
    token_hash text NOT NULL CHECK (token_hash ~ '^[0-9a-f]{64}$'),
    password_hash text,
    may_download boolean NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    ended_at timestamptz,
    -- None when we ended it, after a restore from backup.
    ended_by bigint REFERENCES users (id),
    -- For what the company holds about one person (W11.4).
    words tsvector NOT NULL GENERATED ALWAYS AS (words_of(coalesce(for_whom, ''))) STORED,
    PRIMARY KEY (company_id, id),
    CONSTRAINT share_links_version
        FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id) ON DELETE CASCADE,
    CONSTRAINT share_links_last_ninety_days_at_most
        CHECK (expires_at > created_at AND expires_at <= created_at + interval '90 days'),
    CONSTRAINT share_links_say_whom_they_are_for CHECK ((for_whom IS NULL) = (ended_at IS NOT NULL)),
    CONSTRAINT share_links_ended_by_someone_ended CHECK (ended_by IS NULL OR ended_at IS NOT NULL)
);
CREATE UNIQUE INDEX share_links_by_token ON share_links (token_hash);
CREATE INDEX share_links_by_version ON share_links (company_id, version_id);

ALTER TABLE share_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE share_links FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON share_links TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, DELETE ON share_links TO recordant_purge;
GRANT SELECT, INSERT (company_id, id, version_id, user_id, for_whom, token_hash, password_hash, may_download, created_at, expires_at),
      UPDATE (ended_at, ended_by, for_whom) ON share_links TO recordant_app;
CREATE TRIGGER share_links_read_only_while_leaving BEFORE INSERT ON share_links
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

CREATE FUNCTION share_links_only_end() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF OLD.ended_at IS NOT NULL OR NEW.ended_at IS NULL THEN
        RAISE EXCEPTION 'a share link can only end, and once' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION share_links_only_end() FROM PUBLIC;
CREATE TRIGGER share_links_end_once BEFORE UPDATE ON share_links
    FOR EACH ROW EXECUTE FUNCTION share_links_only_end();

-- 3. Someone who opened one, for each 10 minutes: what they turn to in that
--    time is part of one entry of the Activity log. The visitor is a number
--    made up for their browser, and says nothing of them.
CREATE TABLE share_link_openings (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    link_id varchar(26) NOT NULL,
    visitor varchar(26) NOT NULL CHECK (visitor ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    bucket timestamptz NOT NULL CHECK (extract(epoch FROM bucket) % 600 = 0),
    -- When they first did in that time, which its start may be well before.
    opened_at timestamptz NOT NULL CHECK (opened_at >= bucket AND opened_at < bucket + interval '10 minutes'),
    PRIMARY KEY (company_id, link_id, visitor, bucket),
    CONSTRAINT share_link_openings_link
        FOREIGN KEY (company_id, link_id) REFERENCES share_links (company_id, id) ON DELETE CASCADE
);
ALTER TABLE share_link_openings ENABLE ROW LEVEL SECURITY;
ALTER TABLE share_link_openings FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON share_link_openings TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, DELETE ON share_link_openings TO recordant_purge;
GRANT SELECT, INSERT ON share_link_openings TO recordant_app;
CREATE TRIGGER share_link_openings_read_only_while_leaving BEFORE INSERT ON share_link_openings
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 4. Whether `p_user` may give a Document to someone outside: what the
--    company set, the right to download, and the level on its Folder. Out of
--    a Confidential folder only whoever manages it.
CREATE FUNCTION may_share_outside(p_user bigint, p_document varchar(26)) RETURNS boolean
    LANGUAGE sql STABLE SET search_path = public
    AS $$
    SELECT EXISTS (
        SELECT 1
        FROM companies c
        JOIN memberships m ON m.company_id = c.id AND m.user_id = p_user AND m.deactivated_at IS NULL
        JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
        JOIN documents d ON d.company_id = c.id AND d.id = p_document
        JOIN folders f ON f.company_id = d.company_id AND f.id = d.folder_id
        JOIN folder_access(p_user) a ON a.folder_id = d.folder_id
        WHERE c.id = app_company_id() AND c.status = 'active' AND c.leaving_at IS NULL
          AND r.abilities @> ARRAY['use', 'download']::text[]
          AND d.status = 'filed' AND d.trashed_at IS NULL
          AND (c.share_links = 'manage' AND a.level_rank >= 3
               OR c.share_links = 'contribute' AND a.level_rank >= CASE WHEN f.confidential THEN 3 ELSE 2 END))
$$;
REVOKE ALL ON FUNCTION may_share_outside(bigint, varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION may_share_outside(bigint, varchar) TO recordant_app;

--    How it stands with a link, for those who see it in a list and for
--    whoever opens it alike.
CREATE FUNCTION share_link_state(p_link varchar(26)) RETURNS text
    LANGUAGE sql STABLE SET search_path = public
    AS $$
    SELECT CASE
        WHEN k.ended_at IS NOT NULL THEN 'ended'
        WHEN k.expires_at <= now() THEN 'expired'
        WHEN s.state = 'official' AND s.trashed_at IS NULL AND may_share_outside(k.user_id, v.document_id) THEN 'works'
        ELSE 'stopped' END
    FROM share_links k
    JOIN versions v ON v.company_id = k.company_id AND v.id = k.version_id
    JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
    WHERE k.company_id = app_company_id() AND k.id = p_link
$$;
REVOKE ALL ON FUNCTION share_link_state(varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION share_link_state(varchar) TO recordant_app;

-- 5. Which company a link is of, before any company is known. Whether it
--    still works is asked in the company, every time.
GRANT SELECT (company_id, id, token_hash, expires_at, ended_at) ON share_links TO recordant_lookup;
CREATE POLICY share_link_lookup ON share_links FOR SELECT TO recordant_lookup USING (true);
GRANT CREATE ON SCHEMA public TO recordant_lookup;
SET LOCAL ROLE recordant_lookup;
CREATE FUNCTION share_link_of_token(p_token_hash text) RETURNS TABLE (company_id varchar(26), id varchar(26))
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT k.company_id, k.id FROM share_links k
    JOIN companies c ON c.id = k.company_id
    WHERE k.token_hash = p_token_hash AND k.ended_at IS NULL AND k.expires_at > now() AND c.status = 'active'
$$;
REVOKE ALL ON FUNCTION share_link_of_token(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION share_link_of_token(text) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

-- 6. Whoever opens a link has no account: their entries say where from, and
--    that nobody of ours or of the company did it (0090 has the rest, and 0105
--    looks at the rows that are there).
ALTER TABLE activity_log
    DROP CONSTRAINT activity_log_only_access_records_where_from,
    ADD CONSTRAINT activity_log_only_access_records_where_from CHECK (
        CASE
            WHEN action IN ('activity.exported', 'company.export_downloaded', 'personal_data.exported', 'report.exported')
            THEN version IS NULL AND bucket IS NULL AND ip IS NOT NULL AND device IS NOT NULL
                AND actor_id IS NOT NULL AND subject_id IS NULL
                AND subject_type IS NOT DISTINCT FROM
                    CASE action WHEN 'activity.exported' THEN 'activity_log' ELSE 'company' END
            WHEN action IN ('document.link_opened', 'document.link_downloaded')
            THEN version IS NOT NULL AND bucket IS NULL AND ip IS NOT NULL AND device IS NOT NULL
                AND actor_id IS NULL AND subject_type IS NOT DISTINCT FROM 'document' AND subject_id IS NOT NULL
            ELSE (version IS NULL AND ip IS NULL AND device IS NULL AND bucket IS NULL)
                OR (version IS NOT NULL AND ip IS NOT NULL AND device IS NOT NULL
                    AND actor_id IS NOT NULL AND subject_type = 'document' AND subject_id IS NOT NULL)
        END
    ) NOT VALID;

-- 7. A company that leaves takes them along (D-200). The rest is as it was
--    (0102).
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
        'share_link_openings', 'share_links', 'webhook_events', 'webhooks', 'connections', 'support_access_folders', 'support_accesses', 'pack_parts', 'company_packs', 'disposal_items', 'disposals', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
        'fact_meanings', 'fact_sources', 'facts', 'record_checklists', 'checklist_types', 'checklists', 'document_links', 'document_relations', 'upload_attachments', 'import_files', 'imports', 'uploads', 'document_requests', 'derived_files', 'original_files',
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
        idle_minutes = NULL, sign_in_provider = NULL, sign_in_organisation = NULL, project_word = NULL, project_words = NULL, share_links = 'nobody',
        leaving_at = coalesce(c.leaving_at, now()), deleted_at = now(), deleted_counts = v_counts
    WHERE c.id = v_company;
END
$$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
