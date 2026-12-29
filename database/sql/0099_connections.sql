-- Other software at work in a company, with a key of its own (W15.1, D-240).
-- squawk-ignore-file ban-drop-constraint, constraint-missing-not-valid, adding-not-nullable-field
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. The ability to connect other software. The Admin role has every ability
--    and never changes (0040), so its rule waits for this one statement; and
--    forced row-level security hides company rows from the schema owner who
--    runs migrations, so it is lifted for this transaction alone.
ALTER TABLE roles DROP CONSTRAINT roles_abilities_check;
ALTER TABLE roles ADD CONSTRAINT roles_abilities_check
    CHECK (abilities <@ ARRAY['use', 'download', 'export', 'admin', 'inbox_review', 'connect']::text[]);
ALTER TABLE roles NO FORCE ROW LEVEL SECURITY;
ALTER TABLE roles DISABLE TRIGGER roles_keep_the_presets;
UPDATE roles SET abilities = abilities || 'connect'::text WHERE preset = 'admin';
ALTER TABLE roles ENABLE TRIGGER roles_keep_the_presets;
ALTER TABLE roles FORCE ROW LEVEL SECURITY;

-- As in 0045, with the ability.
CREATE OR REPLACE FUNCTION add_presets(p_company varchar(26)) RETURNS void
    LANGUAGE plpgsql VOLATILE
    AS $$
DECLARE
    staff varchar(26) := new_ulid();
    viewer varchar(26) := new_ulid();
    general varchar(26) := new_ulid();
BEGIN
    INSERT INTO roles (company_id, id, name, abilities, preset) VALUES
        (p_company, new_ulid(), 'Admin', ARRAY['use', 'download', 'export', 'admin', 'inbox_review', 'connect'], 'admin'),
        (p_company, staff, 'Staff', ARRAY['use', 'download'], 'staff'),
        (p_company, viewer, 'Viewer', ARRAY['use'], 'viewer');
    INSERT INTO folders (company_id, id, name) VALUES (p_company, general, 'General');
    INSERT INTO folder_grants (company_id, id, folder_id, role_id, level) VALUES
        (p_company, new_ulid(), general, staff, 'contribute'),
        (p_company, new_ulid(), general, viewer, 'view');
    PERFORM add_document_type_presets(p_company);
    PERFORM add_link_type_presets(p_company);
END
$$;

-- 2. A connection acts as whoever made it, with the scopes they chose. Of its
--    key only a hash is kept, and its last characters, to tell keys apart.
CREATE TABLE connections (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    user_id bigint NOT NULL REFERENCES users (id),
    name text NOT NULL CHECK (name = btrim(name) AND length(name) BETWEEN 1 AND 60),
    scopes text[] NOT NULL CONSTRAINT connections_scopes_are_known
        CHECK (cardinality(scopes) > 0 AND scopes <@ ARRAY['read', 'download', 'write', 'send']::text[]),
    key_hash text NOT NULL CHECK (key_hash ~ '^[0-9a-f]{64}$'),
    key_end text NOT NULL CHECK (length(key_end) = 4),
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    last_used_at timestamptz,
    ended_at timestamptz,
    ended_by bigint REFERENCES users (id),
    PRIMARY KEY (company_id, id),
    CONSTRAINT connections_last_a_year_at_most
        CHECK (expires_at > created_at AND expires_at <= created_at + interval '366 days'),
    CONSTRAINT connections_say_who_ended_them CHECK ((ended_at IS NULL) = (ended_by IS NULL))
);
CREATE UNIQUE INDEX connections_by_key ON connections (key_hash);
CREATE INDEX connections_by_person ON connections (company_id, user_id);

ALTER TABLE connections ENABLE ROW LEVEL SECURITY;
ALTER TABLE connections FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON connections TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, DELETE ON connections TO recordant_purge;
GRANT SELECT, INSERT (company_id, id, user_id, name, scopes, key_hash, key_end, created_at, expires_at),
      UPDATE (last_used_at, ended_at, ended_by) ON connections TO recordant_app;
-- A company that is leaving makes no new ones. Those it has still read, and
-- can be ended.
CREATE TRIGGER connections_read_only_while_leaving BEFORE INSERT ON connections
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- What was given with a key stays as it was given, and one that ended stays
-- ended.
CREATE FUNCTION connections_only_end() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF OLD.ended_at IS NOT NULL THEN
        RAISE EXCEPTION 'a connection that ended stays ended' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION connections_only_end() FROM PUBLIC;
CREATE TRIGGER connections_end_once BEFORE UPDATE ON connections
    FOR EACH ROW EXECUTE FUNCTION connections_only_end();

-- 3. Whose key it is, before any company is known: nothing for one that
--    ended or expired, of a company that is suspended, or of someone who no
--    longer works there. What it may do is asked in the company, every time.
GRANT SELECT (company_id, id, user_id, key_hash, expires_at, ended_at) ON connections TO recordant_lookup;
CREATE POLICY connection_lookup ON connections FOR SELECT TO recordant_lookup USING (true);
GRANT CREATE ON SCHEMA public TO recordant_lookup;
SET LOCAL ROLE recordant_lookup;
CREATE FUNCTION connection_of_key(p_key_hash text) RETURNS TABLE (company_id varchar(26), id varchar(26), user_id bigint)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT k.company_id, k.id, k.user_id
    FROM connections k
    JOIN companies c ON c.id = k.company_id
    JOIN memberships m ON m.company_id = k.company_id AND m.user_id = k.user_id
    WHERE k.key_hash = p_key_hash AND k.ended_at IS NULL AND k.expires_at > now()
      AND c.status = 'active' AND m.deactivated_at IS NULL
$$;
REVOKE ALL ON FUNCTION connection_of_key(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION connection_of_key(text) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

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
        'connections', 'support_access_folders', 'support_accesses', 'pack_parts', 'company_packs', 'disposal_items', 'disposals', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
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
