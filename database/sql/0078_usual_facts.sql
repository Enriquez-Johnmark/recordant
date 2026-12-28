-- Which Facts a Document type usually holds (W14.13, F14.16, D-224): a lease
-- says a monthly rent, an owner and a tenant. The Document's page offers those
-- nobody recorded from it yet. It is a help and never a rule: a Fact names no
-- row of this table, and keeps its name when one changes or goes.

-- squawk-ignore-file constraint-missing-not-valid
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

CREATE TABLE document_type_facts (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    type_id varchar(26) NOT NULL,
    name text NOT NULL,
    kind text NOT NULL CHECK (kind IN ('text', 'date', 'amount', 'number')),
    unit text,
    -- Several may be true at once, as with two tenants of one unit.
    several boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    -- As a Fact's own name and unit (0077).
    CONSTRAINT document_type_facts_name_is_tidy CHECK (text_is_tidy(name, 100)),
    CONSTRAINT document_type_facts_unit_is_of_a_number
        CHECK (unit IS NULL OR (kind = 'number' AND text_is_tidy(unit, 30))),
    CONSTRAINT document_type_facts_type
        FOREIGN KEY (company_id, type_id) REFERENCES document_types (company_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX document_type_facts_one_name ON document_type_facts (company_id, type_id, lower(name));

ALTER TABLE document_type_facts ENABLE ROW LEVEL SECURITY;
ALTER TABLE document_type_facts FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON document_type_facts TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, DELETE ON document_type_facts TO recordant_app, recordant_purge;
GRANT INSERT (company_id, id, type_id, name, kind, unit, several) ON document_type_facts TO recordant_app;
GRANT UPDATE (name, kind, unit, several, updated_at) ON document_type_facts TO recordant_app;

CREATE TRIGGER document_type_facts_read_only_while_leaving
    BEFORE INSERT OR UPDATE OR DELETE ON document_type_facts
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- A type has at most 40, as it has fields (0025). Whoever adds one holds the
-- type's row, so two at once take turns.
CREATE FUNCTION a_type_has_so_many_facts() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    PERFORM 1 FROM document_types t WHERE t.company_id = NEW.company_id AND t.id = NEW.type_id FOR UPDATE;
    IF (SELECT count(*) FROM document_type_facts f
        WHERE f.company_id = NEW.company_id AND f.type_id = NEW.type_id) >= 40 THEN
        RAISE EXCEPTION 'a Document type has at most 40 usual Facts'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER document_type_facts_so_many
    BEFORE INSERT ON document_type_facts
    FOR EACH ROW EXECUTE FUNCTION a_type_has_so_many_facts();
REVOKE ALL ON FUNCTION a_type_has_so_many_facts() FROM PUBLIC;

-- A company that leaves takes them along. The rest is as it was (0077).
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
        'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
        'fact_sources', 'facts', 'document_links', 'document_relations', 'upload_attachments', 'import_files', 'imports', 'uploads', 'derived_files', 'original_files',
        'version_states', 'versions', 'shared_files', 'documents', 'projects', 'contact_people', 'contacts',
        'link_types', 'sensitivity_folders', 'document_type_folders', 'document_type_fields', 'document_type_facts', 'document_types',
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
