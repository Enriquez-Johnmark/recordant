-- Approval chains (W10.1, D-233): who has to approve a Version, in which order,
-- before it becomes Official.
-- squawk-ignore-file ban-drop-constraint, constraint-missing-not-valid, prefer-bigint-over-int
-- The checks of notifications are validated in 0093; the other tables are new, or
-- get a column with a constant default. A position is 1 to 5.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. The steps of a Document type, kept by admins. A step is a role or a
--    person; a role that a step names is not deleted under it.
CREATE TABLE document_type_steps (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    type_id varchar(26) NOT NULL,
    position integer NOT NULL CONSTRAINT document_type_steps_at_most_five CHECK (position BETWEEN 1 AND 5),
    role_id varchar(26),
    user_id bigint,
    PRIMARY KEY (company_id, type_id, position),
    CONSTRAINT document_type_steps_name_one CHECK (num_nonnulls(role_id, user_id) = 1),
    -- Nobody approves two steps, so naming someone twice could never be met.
    CONSTRAINT document_type_steps_a_person_once UNIQUE (company_id, type_id, user_id),
    CONSTRAINT document_type_steps_type
        FOREIGN KEY (company_id, type_id) REFERENCES document_types (company_id, id) ON DELETE CASCADE,
    CONSTRAINT document_type_steps_role FOREIGN KEY (company_id, role_id) REFERENCES roles (company_id, id),
    CONSTRAINT document_type_steps_person FOREIGN KEY (company_id, user_id) REFERENCES memberships (company_id, user_id)
);
CREATE INDEX document_type_steps_by_role ON document_type_steps (company_id, role_id) WHERE role_id IS NOT NULL;
CREATE INDEX document_type_steps_by_person ON document_type_steps (company_id, user_id) WHERE user_id IS NOT NULL;

-- 2. One asking for the approval of one Version, with the steps as they were
--    then. Reasons and notes are in the Activity log alone.
CREATE TABLE approvals (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    version_id varchar(26) NOT NULL,
    document_type_id varchar(26) NOT NULL,
    state text NOT NULL DEFAULT 'open'
        CONSTRAINT approvals_state_is_known CHECK (state IN ('open', 'approved', 'rejected', 'cancelled')),
    asked_by bigint NOT NULL,
    asked_at timestamptz NOT NULL DEFAULT now(),
    ended_by bigint,
    ended_at timestamptz,
    PRIMARY KEY (company_id, id),
    CONSTRAINT approvals_that_ended_say_when CHECK (
        (ended_at IS NOT NULL) = (state <> 'open') AND (ended_by IS NOT NULL) = (state <> 'open')),
    CONSTRAINT approvals_version
        FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id) ON DELETE CASCADE,
    CONSTRAINT approvals_document_type
        FOREIGN KEY (company_id, document_type_id) REFERENCES document_types (company_id, id) ON DELETE CASCADE,
    CONSTRAINT approvals_asked_by FOREIGN KEY (company_id, asked_by) REFERENCES memberships (company_id, user_id),
    CONSTRAINT approvals_ended_by FOREIGN KEY (company_id, ended_by) REFERENCES memberships (company_id, user_id)
);
CREATE UNIQUE INDEX approvals_one_at_a_time ON approvals (company_id, version_id) WHERE state = 'open';
CREATE INDEX approvals_by_version ON approvals (company_id, version_id);
CREATE INDEX approvals_by_document_type ON approvals (company_id, document_type_id);
CREATE INDEX approvals_by_asked_by ON approvals (company_id, asked_by);
CREATE INDEX approvals_by_ended_by ON approvals (company_id, ended_by) WHERE ended_by IS NOT NULL;

CREATE TABLE approval_steps (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    approval_id varchar(26) NOT NULL,
    position integer NOT NULL CONSTRAINT approval_steps_at_most_five CHECK (position BETWEEN 1 AND 5),
    -- Neither, once the role it named was deleted.
    role_id varchar(26),
    user_id bigint,
    decided_by bigint,
    decided_at timestamptz,
    PRIMARY KEY (company_id, approval_id, position),
    CONSTRAINT approval_steps_name_one_at_most CHECK (num_nonnulls(role_id, user_id) <= 1),
    CONSTRAINT approval_steps_say_who_and_when CHECK ((decided_by IS NULL) = (decided_at IS NULL)),
    CONSTRAINT approval_steps_nobody_twice UNIQUE (company_id, approval_id, decided_by),
    CONSTRAINT approval_steps_approval
        FOREIGN KEY (company_id, approval_id) REFERENCES approvals (company_id, id) ON DELETE CASCADE,
    CONSTRAINT approval_steps_role
        FOREIGN KEY (company_id, role_id) REFERENCES roles (company_id, id) ON DELETE SET NULL (role_id),
    CONSTRAINT approval_steps_person FOREIGN KEY (company_id, user_id) REFERENCES memberships (company_id, user_id),
    CONSTRAINT approval_steps_decided_by FOREIGN KEY (company_id, decided_by) REFERENCES memberships (company_id, user_id)
);
CREATE INDEX approval_steps_by_role ON approval_steps (company_id, role_id) WHERE role_id IS NOT NULL;
CREATE INDEX approval_steps_by_person ON approval_steps (company_id, user_id) WHERE user_id IS NOT NULL;
CREATE INDEX approval_steps_by_decided_by ON approval_steps (company_id, decided_by) WHERE decided_by IS NOT NULL;

-- What was decided stays, step after step, and by others than whoever asked.
CREATE FUNCTION decide_in_turn() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF OLD.decided_at IS NOT NULL AND (NEW.decided_by, NEW.decided_at) IS DISTINCT FROM (OLD.decided_by, OLD.decided_at) THEN
        RAISE EXCEPTION 'a step that was approved stays approved'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF OLD.decided_at IS NULL AND NEW.decided_at IS NOT NULL
       AND (NOT EXISTS (SELECT 1 FROM approvals a
                        WHERE a.company_id = NEW.company_id AND a.id = NEW.approval_id
                          AND a.state = 'open' AND a.asked_by <> NEW.decided_by)
            OR EXISTS (SELECT 1 FROM approval_steps s
                       WHERE s.company_id = NEW.company_id AND s.approval_id = NEW.approval_id
                         AND s.position < NEW.position AND s.decided_at IS NULL)) THEN
        RAISE EXCEPTION 'steps are approved in turn, and not by whoever asked'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER approval_steps_in_turn BEFORE UPDATE ON approval_steps
    FOR EACH ROW EXECUTE FUNCTION decide_in_turn();

CREATE FUNCTION end_an_approval_once() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF OLD.state <> 'open' THEN
        RAISE EXCEPTION 'an approval that ended stays as it ended'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NEW.state = 'approved'
       AND (NOT EXISTS (SELECT 1 FROM approval_steps s WHERE s.company_id = NEW.company_id AND s.approval_id = NEW.id)
            OR EXISTS (SELECT 1 FROM approval_steps s
                       WHERE s.company_id = NEW.company_id AND s.approval_id = NEW.id AND s.decided_at IS NULL)) THEN
        RAISE EXCEPTION 'every step has to approve first'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER approvals_end_once BEFORE UPDATE ON approvals
    FOR EACH ROW EXECUTE FUNCTION end_an_approval_once();

-- 3. A Version of a type with steps becomes Official with an approval for
--    that type, or marked as made so without one.
ALTER TABLE version_states ADD COLUMN unapproved boolean NOT NULL DEFAULT false;
GRANT UPDATE (unapproved) ON version_states TO recordant_app;

CREATE FUNCTION official_needs_approval() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
DECLARE
    v_type varchar(26);
BEGIN
    SELECT d.document_type_id INTO v_type FROM documents d
    WHERE d.company_id = NEW.company_id AND d.id = NEW.document_id;
    IF NEW.unapproved OR NOT EXISTS (
        SELECT 1 FROM document_type_steps t WHERE t.company_id = NEW.company_id AND t.type_id = v_type) THEN
        RETURN NEW;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM approvals a
                   WHERE a.company_id = NEW.company_id AND a.version_id = NEW.version_id
                     AND a.document_type_id = v_type AND a.state = 'approved') THEN
        RAISE EXCEPTION 'this Document type needs approval before a Version is Official'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER version_states_approved BEFORE UPDATE ON version_states
    FOR EACH ROW WHEN (NEW.state = 'official' AND OLD.state <> 'official')
    EXECUTE FUNCTION official_needs_approval();

REVOKE ALL ON FUNCTION decide_in_turn(), end_an_approval_once(), official_needs_approval() FROM PUBLIC;

-- 4. What waits for someone: the approvals whose turn it is for them. Whether
--    they can see the Version is asked by whoever calls this.
CREATE FUNCTION approvals_for(p_user bigint)
    RETURNS TABLE (approval_id varchar(26), version_id varchar(26), document_type_id varchar(26), step integer)
    LANGUAGE sql STABLE SECURITY INVOKER SET search_path = public
    AS $$
    SELECT a.id, a.version_id, a.document_type_id, s.position
    FROM approvals a
    JOIN LATERAL (
        SELECT n.position, n.role_id, n.user_id FROM approval_steps n
        WHERE n.company_id = a.company_id AND n.approval_id = a.id AND n.decided_at IS NULL
        ORDER BY n.position LIMIT 1
    ) s ON true
    JOIN memberships m ON m.company_id = a.company_id AND m.user_id = p_user AND m.deactivated_at IS NULL
    WHERE a.company_id = app_company_id() AND a.state = 'open' AND a.asked_by <> p_user
      AND (s.user_id = p_user OR s.role_id = m.role_id)
      AND NOT EXISTS (SELECT 1 FROM approval_steps e
                      WHERE e.company_id = a.company_id AND e.approval_id = a.id AND e.decided_by = p_user)
$$;
REVOKE ALL ON FUNCTION approvals_for(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION approvals_for(bigint) TO recordant_app;

DO $$
DECLARE
    v_table text;
BEGIN
    FOREACH v_table IN ARRAY ARRAY['document_type_steps', 'approvals', 'approval_steps'] LOOP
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
GRANT SELECT, INSERT, DELETE ON document_type_steps TO recordant_app;
GRANT SELECT, INSERT (company_id, id, version_id, document_type_id, asked_by), UPDATE (state, ended_by, ended_at)
    ON approvals TO recordant_app;
GRANT SELECT, INSERT (company_id, approval_id, position, role_id, user_id), UPDATE (decided_by, decided_at)
    ON approval_steps TO recordant_app;

-- The worker files what was sent for a Contact or Project, and has to know
-- that such a type is filed as a Draft; never who approves.
CREATE POLICY company_isolation_worker ON document_type_steps TO recordant_worker
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT (company_id, type_id) ON document_type_steps TO recordant_worker;

-- 5. People are told when it is their turn, and how it ended.
ALTER TABLE notifications
    DROP CONSTRAINT notifications_kind_is_known,
    DROP CONSTRAINT notifications_name_the_version,
    ADD CONSTRAINT notifications_kind_is_known CHECK (
        kind IN ('filed', 'version_added', 'version_official', 'version_withdrawn', 'expiry', 'review',
                 'commented', 'mentioned', 'requested', 'request_due', 'request_filled',
                 'approval_asked', 'approved', 'approval_rejected')) NOT VALID,
    ADD CONSTRAINT notifications_name_the_version CHECK (
        (version_id IS NOT NULL) = (kind LIKE 'version%' OR kind LIKE 'approv%')) NOT VALID;

-- 6. A company that leaves takes all of this along. The rest is as it was
--    (0088).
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
