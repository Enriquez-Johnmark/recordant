-- Industry packs: what our staff build, and what a company took of one
-- (W13.1, D-238).
-- squawk-ignore-file prefer-bigint-over-int
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. A pack as our staff work on it. No company sees this row's draft: only
--    what was published. `edits` counts the saves, so that one made from an
--    older page is refused.
CREATE TABLE packs (
    id varchar(26) PRIMARY KEY CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    name text NOT NULL CONSTRAINT packs_name_is_tidy CHECK (text_is_tidy(name, 80)),
    draft jsonb NOT NULL CONSTRAINT packs_draft_is_a_pack
        CHECK (jsonb_typeof(draft) = 'object' AND octet_length(draft::text) <= 1000000),
    edits integer NOT NULL DEFAULT 0,
    -- No longer offered to a company that does not have it.
    withdrawn_at timestamptz,
    created_by bigint NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX packs_one_name ON packs (lower(name));

-- 2. What was published, which never changes: a company was shown it.
CREATE TABLE pack_versions (
    pack_id varchar(26) NOT NULL REFERENCES packs (id),
    number integer NOT NULL CHECK (number >= 1),
    content jsonb NOT NULL CONSTRAINT pack_versions_content_is_a_pack CHECK (jsonb_typeof(content) = 'object'),
    published_by bigint NOT NULL REFERENCES users (id),
    published_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (pack_id, number)
);

CREATE FUNCTION pack_versions_stay() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF TG_OP <> 'INSERT' THEN
        RAISE EXCEPTION 'a published version of a pack never changes'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    PERFORM 1 FROM packs p WHERE p.id = NEW.pack_id FOR UPDATE;
    IF NEW.number <> (SELECT coalesce(max(v.number), 0) + 1 FROM pack_versions v WHERE v.pack_id = NEW.pack_id) THEN
        RAISE EXCEPTION 'the versions of a pack are numbered one after another'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION pack_versions_stay() FROM PUBLIC;
CREATE TRIGGER pack_versions_stay BEFORE INSERT OR UPDATE OR DELETE ON pack_versions
    FOR EACH ROW EXECUTE FUNCTION pack_versions_stay();

GRANT SELECT, INSERT (id, name, draft, created_by), UPDATE (name, draft, edits, withdrawn_at, updated_at), DELETE
    ON packs TO recordant_app;
GRANT SELECT, INSERT (pack_id, number, content, published_by) ON pack_versions TO recordant_app;

-- 3. The packs a company switched on, and the version it saw last. The row
--    stays when it is switched off, with the day.
CREATE TABLE company_packs (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    pack_id varchar(26) NOT NULL,
    number integer NOT NULL,
    off_at timestamptz,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, pack_id),
    CONSTRAINT company_packs_version FOREIGN KEY (pack_id, number) REFERENCES pack_versions (pack_id, number)
);

-- 4. Which Document type or Folder of the company came from which part of a
--    pack, whatever it is called now. It goes with the type or the Folder.
CREATE TABLE pack_parts (
    company_id varchar(26) NOT NULL,
    pack_id varchar(26) NOT NULL,
    kind text NOT NULL CHECK (kind IN ('type', 'folder')),
    key text NOT NULL CHECK (key ~ '^[a-z][a-z0-9_]{0,59}$'),
    document_type_id varchar(26),
    folder_id varchar(26),
    -- Up to which version the fields of a type were taken.
    number integer NOT NULL,
    PRIMARY KEY (company_id, pack_id, kind, key),
    CONSTRAINT pack_parts_are_one_thing CHECK (
        (kind = 'type') = (document_type_id IS NOT NULL) AND (kind = 'folder') = (folder_id IS NOT NULL)),
    CONSTRAINT pack_parts_of_a_pack
        FOREIGN KEY (company_id, pack_id) REFERENCES company_packs (company_id, pack_id),
    CONSTRAINT pack_parts_version FOREIGN KEY (pack_id, number) REFERENCES pack_versions (pack_id, number),
    CONSTRAINT pack_parts_document_type FOREIGN KEY (company_id, document_type_id)
        REFERENCES document_types (company_id, id) ON DELETE CASCADE,
    CONSTRAINT pack_parts_folder FOREIGN KEY (company_id, folder_id)
        REFERENCES folders (company_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX pack_parts_by_type ON pack_parts (company_id, document_type_id) WHERE document_type_id IS NOT NULL;
CREATE UNIQUE INDEX pack_parts_by_folder ON pack_parts (company_id, folder_id) WHERE folder_id IS NOT NULL;

ALTER TABLE company_packs ENABLE ROW LEVEL SECURITY;
ALTER TABLE company_packs FORCE ROW LEVEL SECURITY;
ALTER TABLE pack_parts ENABLE ROW LEVEL SECURITY;
ALTER TABLE pack_parts FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON company_packs TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
CREATE POLICY company_isolation ON pack_parts TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, DELETE ON company_packs, pack_parts TO recordant_purge;
GRANT SELECT, INSERT (company_id, pack_id, number), UPDATE (number, off_at, updated_at) ON company_packs TO recordant_app;
GRANT SELECT, INSERT (company_id, pack_id, kind, key, document_type_id, folder_id, number), UPDATE (number)
    ON pack_parts TO recordant_app;
CREATE TRIGGER company_packs_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON company_packs
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();
CREATE TRIGGER pack_parts_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON pack_parts
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 5. A company that leaves takes them along (D-200).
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
        'support_access_folders', 'support_accesses', 'pack_parts', 'company_packs', 'disposal_items', 'disposals', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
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
