-- Document requests, and the lists of what a Contact or a Project should have
-- (W10.3, D-231).
-- squawk-ignore-file ban-drop-constraint, ban-drop-not-null, constraint-missing-not-valid, require-concurrent-index-creation
-- The checks of tables that have rows are validated in 0089, so that this one
-- holds nobody up; the columns the indexes are on are new.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. A Document someone is asked for. It gives nobody access.
CREATE TABLE document_requests (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    contact_id varchar(26),
    project_id varchar(26),
    document_type_id varchar(26),
    -- What is needed, in words; gone once the request is filled or cancelled.
    needed text CONSTRAINT document_requests_needed_is_tidy CHECK (text_is_tidy(needed, 200)),
    asked_of bigint NOT NULL,
    asked_by bigint NOT NULL,
    asked_at timestamptz NOT NULL DEFAULT now(),
    due_on date CONSTRAINT document_requests_due_in_range CHECK (due_on BETWEEN DATE '1900-01-01' AND DATE '2100-12-31'),
    -- The fewest days before that day it was reminded of; none for never yet.
    reminded_days bigint,
    state text NOT NULL DEFAULT 'open' CONSTRAINT document_requests_state_is_known CHECK (state IN ('open', 'filled', 'cancelled')),
    ended_at timestamptz,
    ended_by bigint REFERENCES users (id),
    -- What filled it; none once that was deleted for good.
    document_id varchar(26),
    words tsvector NOT NULL GENERATED ALWAYS AS (words_of(coalesce(needed, ''))) STORED,
    PRIMARY KEY (company_id, id),
    CONSTRAINT document_requests_are_for_one CHECK (num_nonnulls(contact_id, project_id) = 1),
    CONSTRAINT document_requests_that_ended_say_when CHECK (
        (ended_at IS NOT NULL) = (state <> 'open') AND (ended_by IS NOT NULL) = (state <> 'open')
        AND (state = 'open' OR needed IS NULL) AND (document_id IS NULL OR state = 'filled')),
    CONSTRAINT document_requests_contact FOREIGN KEY (company_id, contact_id) REFERENCES contacts (company_id, id),
    CONSTRAINT document_requests_project FOREIGN KEY (company_id, project_id) REFERENCES projects (company_id, id),
    CONSTRAINT document_requests_document_type
        FOREIGN KEY (company_id, document_type_id) REFERENCES document_types (company_id, id)
        ON DELETE SET NULL (document_type_id),
    CONSTRAINT document_requests_asked_of FOREIGN KEY (company_id, asked_of) REFERENCES memberships (company_id, user_id),
    CONSTRAINT document_requests_asked_by FOREIGN KEY (company_id, asked_by) REFERENCES memberships (company_id, user_id),
    CONSTRAINT document_requests_document
        FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id) ON DELETE SET NULL (document_id)
);
CREATE INDEX document_requests_by_contact ON document_requests (company_id, contact_id) WHERE contact_id IS NOT NULL;
CREATE INDEX document_requests_by_project ON document_requests (company_id, project_id) WHERE project_id IS NOT NULL;
CREATE INDEX document_requests_by_asked_of ON document_requests (company_id, asked_of, state);
CREATE INDEX document_requests_by_asked_by ON document_requests (company_id, asked_by, state);
CREATE INDEX document_requests_by_document ON document_requests (company_id, document_id) WHERE document_id IS NOT NULL;
CREATE INDEX document_requests_by_type ON document_requests (company_id, document_type_id);
CREATE INDEX document_requests_due ON document_requests (company_id, due_on) WHERE state = 'open';

-- One that ended stays as it ended.
CREATE FUNCTION keep_ended_requests() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF OLD.state <> 'open' AND (NEW.state, NEW.ended_at, NEW.ended_by) IS DISTINCT FROM (OLD.state, OLD.ended_at, OLD.ended_by)
       OR OLD.state <> 'open' AND NEW.document_id IS NOT NULL AND NEW.document_id IS DISTINCT FROM OLD.document_id THEN
        RAISE EXCEPTION 'a request that ended stays as it ended'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER document_requests_stay_ended BEFORE UPDATE ON document_requests
    FOR EACH ROW EXECUTE FUNCTION keep_ended_requests();
REVOKE ALL ON FUNCTION keep_ended_requests() FROM PUBLIC;

-- Which request a file is for.
ALTER TABLE upload_attachments
    ADD COLUMN request_id varchar(26),
    ADD CONSTRAINT upload_attachments_request
        FOREIGN KEY (company_id, request_id) REFERENCES document_requests (company_id, id)
        ON DELETE SET NULL (request_id) NOT VALID;
CREATE INDEX upload_attachments_by_request ON upload_attachments (company_id, request_id) WHERE request_id IS NOT NULL;

-- A type that someone is asked for a Document of is in use too (0025).
CREATE OR REPLACE FUNCTION keep_document_types_in_use() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF current_user = 'recordant_purge' THEN
        RETURN OLD;
    END IF;
    IF OLD.preset_key IS NOT NULL THEN
        RAISE EXCEPTION 'a preset is never deleted; retire it instead'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF EXISTS (SELECT 1 FROM documents d
               WHERE d.company_id = OLD.company_id AND d.document_type_id = OLD.id)
       OR EXISTS (SELECT 1 FROM document_requests q
                  WHERE q.company_id = OLD.company_id AND q.document_type_id = OLD.id AND q.state = 'open') THEN
        RAISE EXCEPTION 'a Document type in use is never deleted; retire it instead'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN OLD;
END
$$;

-- 2. The lists admins keep of the types a Contact or a Project should have.
CREATE TABLE checklists (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    name text NOT NULL CONSTRAINT checklists_name_is_tidy CHECK (text_is_tidy(name, 100)),
    is_for text NOT NULL CONSTRAINT checklists_are_for_one CHECK (is_for IN ('contact', 'project')),
    created_by bigint NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    UNIQUE (company_id, id, is_for)
);
CREATE UNIQUE INDEX checklists_one_name ON checklists (company_id, is_for, lower(name));

CREATE TABLE checklist_types (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    checklist_id varchar(26) NOT NULL,
    document_type_id varchar(26) NOT NULL,
    PRIMARY KEY (company_id, checklist_id, document_type_id),
    CONSTRAINT checklist_types_checklist
        FOREIGN KEY (company_id, checklist_id) REFERENCES checklists (company_id, id) ON DELETE CASCADE,
    CONSTRAINT checklist_types_document_type
        FOREIGN KEY (company_id, document_type_id) REFERENCES document_types (company_id, id) ON DELETE CASCADE
);
CREATE INDEX checklist_types_by_type ON checklist_types (company_id, document_type_id);

-- The one a Contact or a Project has.
CREATE TABLE record_checklists (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    checklist_id varchar(26) NOT NULL,
    contact_id varchar(26),
    project_id varchar(26),
    is_for text NOT NULL GENERATED ALWAYS AS (CASE WHEN contact_id IS NULL THEN 'project' ELSE 'contact' END) STORED,
    CONSTRAINT record_checklists_are_of_one CHECK (num_nonnulls(contact_id, project_id) = 1),
    CONSTRAINT record_checklists_one_of_a_contact UNIQUE (company_id, contact_id),
    CONSTRAINT record_checklists_one_of_a_project UNIQUE (company_id, project_id),
    CONSTRAINT record_checklists_checklist
        FOREIGN KEY (company_id, checklist_id, is_for) REFERENCES checklists (company_id, id, is_for) ON DELETE CASCADE,
    CONSTRAINT record_checklists_contact FOREIGN KEY (company_id, contact_id) REFERENCES contacts (company_id, id),
    CONSTRAINT record_checklists_project FOREIGN KEY (company_id, project_id) REFERENCES projects (company_id, id)
);
CREATE INDEX record_checklists_by_checklist ON record_checklists (company_id, checklist_id);

DO $$
DECLARE
    v_table text;
BEGIN
    FOREACH v_table IN ARRAY ARRAY['document_requests', 'checklists', 'checklist_types', 'record_checklists'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', v_table);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', v_table);
        EXECUTE format('CREATE POLICY company_isolation ON %I TO recordant_app, recordant_purge
            USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id())', v_table);
        EXECUTE format('CREATE TRIGGER %I BEFORE INSERT OR UPDATE OR DELETE ON %I
            FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving()', v_table || '_read_only_while_leaving', v_table);
        EXECUTE format('GRANT SELECT, DELETE ON %I TO recordant_purge', v_table);
    END LOOP;
END
$$;
GRANT SELECT, INSERT (company_id, id, contact_id, project_id, document_type_id, needed, asked_of, asked_by, due_on, reminded_days),
      UPDATE (needed, reminded_days, state, ended_at, ended_by, document_id) ON document_requests TO recordant_app;
GRANT UPDATE (needed) ON document_requests TO recordant_purge;
GRANT SELECT, DELETE, INSERT (company_id, id, name, is_for, created_by), UPDATE (name) ON checklists TO recordant_app;
GRANT SELECT, DELETE, INSERT ON checklist_types TO recordant_app;
GRANT SELECT, DELETE, INSERT (company_id, checklist_id, contact_id, project_id) ON record_checklists TO recordant_app;

-- The worker files what was sent, and so fills what it was sent for. It
-- learns nothing of what was asked for in words.
CREATE POLICY company_isolation_worker ON document_requests TO recordant_worker
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT (company_id, id, document_type_id, asked_by, state), UPDATE (needed, state, ended_at, ended_by, document_id)
    ON document_requests TO recordant_worker;

-- 3. People are told of a request: that they are asked, that its day comes,
--    and that theirs was filled.
ALTER TABLE notifications ALTER COLUMN document_id DROP NOT NULL;
ALTER TABLE notifications
    ADD COLUMN request_id varchar(26),
    ADD CONSTRAINT notifications_request
        FOREIGN KEY (company_id, request_id) REFERENCES document_requests (company_id, id) ON DELETE CASCADE NOT VALID,
    DROP CONSTRAINT notifications_kind_is_known,
    DROP CONSTRAINT notifications_name_the_day,
    ADD CONSTRAINT notifications_kind_is_known CHECK (
        kind IN ('filed', 'version_added', 'version_official', 'version_withdrawn', 'expiry', 'review',
                 'commented', 'mentioned', 'requested', 'request_due', 'request_filled')) NOT VALID,
    ADD CONSTRAINT notifications_name_the_day CHECK (
        (day IS NOT NULL) = (kind IN ('expiry', 'review', 'request_due'))) NOT VALID,
    ADD CONSTRAINT notifications_name_what_it_is_about CHECK (
        (request_id IS NOT NULL) = (kind LIKE 'request%') AND (document_id IS NULL) = (kind LIKE 'request%')) NOT VALID;
CREATE INDEX notifications_by_request ON notifications (company_id, request_id) WHERE request_id IS NOT NULL;
GRANT INSERT (request_id) ON notifications TO recordant_app, recordant_worker;

-- 4. Erasing a Contact takes what was asked for of it along, and a company
--    that leaves takes all of this. The rest is as it was (0077, 0078).
GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;

-- A checklist's name is typed, like a Document type's.
CREATE OR REPLACE FUNCTION details_can_be_erased(p_action text) RETURNS boolean
    LANGUAGE sql IMMUTABLE SET search_path = public
    AS $$
    SELECT split_part(p_action, '.', 1) IN ('document', 'version', 'contact', 'project', 'document_type',
                                            'link_type', 'filter', 'invitation', 'upload', 'checklist')
        OR p_action IN ('folder.created', 'folder.renamed', 'folder.deleted')
$$;
CREATE OR REPLACE FUNCTION erase_contact(p_contact varchar(26)) RETURNS void
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    PERFORM erasure_is_kept('contact', ARRAY[p_contact]);
    UPDATE contacts c
    SET name = 'Erased Contact', client = false, supplier = false, tin = NULL, address = NULL, email = NULL,
        phone = NULL, revision = c.revision + 1, updated_at = now(), erased_at = now()
    WHERE c.company_id = app_company_id() AND c.id = p_contact AND c.deleted_at IS NOT NULL
      AND c.erased_at IS NULL;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'only a deleted Contact can be erased'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    DELETE FROM contact_people p WHERE p.company_id = app_company_id() AND p.contact_id = p_contact;
    UPDATE document_requests q SET needed = NULL
    WHERE q.company_id = app_company_id() AND q.contact_id = p_contact AND q.needed IS NOT NULL;
    PERFORM empty_facts(ARRAY(
        SELECT f.id FROM facts f WHERE f.company_id = app_company_id() AND f.contact_id = p_contact));
    PERFORM blank_payloads(ARRAY(
        SELECT l.id FROM activity_log l
        WHERE l.company_id = app_company_id() AND l.subject_type = 'contact' AND l.subject_id = p_contact
        UNION
        SELECT l.id FROM activity_log l
        JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
        WHERE l.company_id = app_company_id() AND l.action LIKE 'version.fact\_%' AND p.payload ->> 'other_id' = p_contact));
END
$$;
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
        'fact_sources', 'facts', 'record_checklists', 'checklist_types', 'checklists', 'document_links', 'document_relations', 'upload_attachments', 'import_files', 'imports', 'uploads', 'document_requests', 'derived_files', 'original_files',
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
