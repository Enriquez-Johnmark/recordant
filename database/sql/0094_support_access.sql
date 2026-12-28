-- Support access (W9.1, D-057, D-234): someone of our staff can read in a
-- company for some hours, once an admin of it said so.
-- squawk-ignore-file prefer-bigint-over-smallint, constraint-missing-not-valid, ban-drop-constraint
-- Hours are 1 to 24.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. One asking, and what became of it. An emergency is approved by a second
--    one of us instead, for one hour.
CREATE TABLE support_accesses (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    kind text NOT NULL CONSTRAINT support_accesses_kind_is_known CHECK (kind IN ('asked', 'emergency')),
    staff_id bigint NOT NULL REFERENCES users (id),
    -- A company sees the names of its own people alone (0007), so ours are
    -- written down here, by the database.
    staff_name text NOT NULL,
    ticket text NOT NULL CHECK (ticket = btrim(ticket) AND length(ticket) BETWEEN 1 AND 40),
    reason text NOT NULL CHECK (reason = btrim(reason) AND length(reason) BETWEEN 1 AND 500),
    hours smallint NOT NULL CHECK (hours BETWEEN 1 AND 24),
    wants_downloads boolean NOT NULL DEFAULT false,
    asked_at timestamptz NOT NULL DEFAULT now(),
    state text NOT NULL DEFAULT 'waiting'
        CONSTRAINT support_accesses_state_is_known
            CHECK (state IN ('waiting', 'open', 'refused', 'withdrawn', 'ended')),
    decided_by bigint REFERENCES users (id),
    decided_at timestamptz,
    -- The second one of us, for an emergency.
    second_name text,
    ends_at timestamptz,
    downloads boolean NOT NULL DEFAULT false,
    ended_by bigint REFERENCES users (id),
    ended_at timestamptz,
    PRIMARY KEY (company_id, id),
    CONSTRAINT support_accesses_emergency_is_short
        CHECK (kind = 'asked' OR (hours = 1 AND NOT wants_downloads AND NOT downloads)),
    CONSTRAINT support_accesses_say_who_decided CHECK (
        (decided_by IS NULL) = (decided_at IS NULL)
        AND (decided_by IS NOT NULL) = (state IN ('open', 'refused', 'ended'))
        AND (ends_at IS NOT NULL) = (state IN ('open', 'ended'))
        AND (second_name IS NOT NULL) = (kind = 'emergency' AND decided_by IS NOT NULL)),
    CONSTRAINT support_accesses_say_who_ended CHECK (
        (ended_by IS NULL) = (ended_at IS NULL)
        AND (ended_by IS NOT NULL) = (state IN ('withdrawn', 'ended')))
);
CREATE INDEX support_accesses_by_staff ON support_accesses (company_id, staff_id, ends_at);
CREATE INDEX support_accesses_by_time ON support_accesses (asked_at);

-- 2. The Folders it opens, written down when it is approved: each with the
--    list of people it had then, and whether it was Confidential. One that
--    gets a list of its own later, or becomes Confidential, is closed again.
CREATE TABLE support_access_folders (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    access_id varchar(26) NOT NULL,
    folder_id varchar(26) NOT NULL,
    acl_folder_id varchar(26) NOT NULL,
    confidential boolean NOT NULL,
    PRIMARY KEY (company_id, access_id, folder_id),
    CONSTRAINT support_access_folders_access
        FOREIGN KEY (company_id, access_id) REFERENCES support_accesses (company_id, id) ON DELETE CASCADE,
    CONSTRAINT support_access_folders_folder
        FOREIGN KEY (company_id, folder_id) REFERENCES folders (company_id, id) ON DELETE CASCADE
);
CREATE INDEX support_access_folders_by_folder ON support_access_folders (company_id, folder_id);

DO $$
DECLARE
    v_table text;
BEGIN
    FOREACH v_table IN ARRAY ARRAY['support_accesses', 'support_access_folders'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', v_table);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', v_table);
        EXECUTE format('CREATE POLICY company_isolation ON %I TO recordant_app, recordant_worker, recordant_purge
            USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id())', v_table);
        EXECUTE format('CREATE TRIGGER %I BEFORE INSERT OR UPDATE OR DELETE ON %I
            FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving()', v_table || '_read_only_while_leaving', v_table);
        EXECUTE format('GRANT SELECT, DELETE ON %I TO recordant_purge', v_table);
    END LOOP;
END
$$;
GRANT SELECT, INSERT (company_id, id, kind, staff_id, ticket, reason, hours, wants_downloads),
      UPDATE (state, decided_by, ends_at, downloads, ended_by)
    ON support_accesses TO recordant_app;
GRANT SELECT, INSERT ON support_access_folders TO recordant_app;
-- The worker asks for levels and abilities as the app does (0048).
GRANT SELECT (company_id, id, staff_id, state, ends_at, downloads) ON support_accesses TO recordant_worker;
GRANT SELECT ON support_access_folders TO recordant_worker;

-- 3. The name of one of our staff; none for anyone else. Inside a company the
--    app cannot look them up.
GRANT CREATE ON SCHEMA public TO recordant_lookup;
SET LOCAL ROLE recordant_lookup;
CREATE FUNCTION our_staff(p_user bigint) RETURNS text
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$ SELECT u.name FROM users u WHERE u.id = p_user AND u.is_staff $$;
REVOKE ALL ON FUNCTION our_staff(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION our_staff(bigint) TO recordant_app;
RESET ROLE;

CREATE FUNCTION support_access_in_order() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        NEW.staff_name := our_staff(NEW.staff_id);
        IF NEW.staff_name IS NULL OR NEW.state <> 'waiting' THEN
            RAISE EXCEPTION 'only our staff ask for support access, and someone else decides'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
        RETURN NEW;
    END IF;
    IF (OLD.state, NEW.state) NOT IN (('waiting', 'open'), ('waiting', 'refused'), ('waiting', 'withdrawn'), ('open', 'ended')) THEN
        RAISE EXCEPTION 'support access that is over stays over'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NEW.state = 'withdrawn' OR NEW.state = 'ended' THEN
        NEW.ended_at := now();
        IF (NEW.decided_by, NEW.ends_at, NEW.downloads) IS DISTINCT FROM (OLD.decided_by, OLD.ends_at, OLD.downloads) THEN
            RAISE EXCEPTION 'what was decided about support access stays'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
        RETURN NEW;
    END IF;
    NEW.decided_at := now();
    IF OLD.asked_at <= now() - interval '12 hours' THEN
        RAISE EXCEPTION 'this was asked more than 12 hours ago'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NEW.kind = 'emergency' THEN
        NEW.second_name := our_staff(NEW.decided_by);
        IF NEW.second_name IS NULL OR NEW.decided_by = NEW.staff_id THEN
            RAISE EXCEPTION 'an emergency takes a second one of our staff'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
    ELSIF NOT EXISTS (SELECT 1 FROM memberships m
                      JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
                      WHERE m.company_id = NEW.company_id AND m.user_id = NEW.decided_by
                        AND m.deactivated_at IS NULL AND 'admin' = ANY (r.abilities)) THEN
        RAISE EXCEPTION 'only an admin of the company decides about support access'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NEW.ends_at > now() + make_interval(hours => NEW.hours) OR (NEW.downloads AND NOT NEW.wants_downloads) THEN
        RAISE EXCEPTION 'support access gives no more than was asked for'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER support_accesses_in_order BEFORE INSERT OR UPDATE ON support_accesses
    FOR EACH ROW EXECUTE FUNCTION support_access_in_order();

-- Which Folders is part of the decision: none is added afterwards.
CREATE FUNCTION support_folders_with_the_decision() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM support_accesses a
                   WHERE a.company_id = NEW.company_id AND a.id = NEW.access_id AND a.state = 'waiting'
                     AND NOT (a.kind = 'emergency' AND NEW.confidential)) THEN
        RAISE EXCEPTION 'Folders are opened when support access is approved, and no Confidential one in an emergency'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER support_access_folders_in_order BEFORE INSERT ON support_access_folders
    FOR EACH ROW EXECUTE FUNCTION support_folders_with_the_decision();
REVOKE ALL ON FUNCTION support_access_in_order(), support_folders_with_the_decision() FROM PUBLIC;

-- 4. The access someone of ours has at this moment. The time is asked here,
--    each time, so it ends with nobody doing anything.
CREATE FUNCTION support_now(p_user bigint)
    RETURNS TABLE (company_id varchar(26), access_id varchar(26), downloads boolean)
    LANGUAGE sql STABLE SECURITY INVOKER SET search_path = public
    AS $$
    SELECT a.company_id, a.id, a.downloads FROM support_accesses a
    WHERE a.company_id = app_company_id() AND a.staff_id = p_user AND a.state = 'open' AND a.ends_at > now()
$$;
REVOKE ALL ON FUNCTION support_now(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION support_now(bigint) TO recordant_app, recordant_worker;

--    It is one more way into a Folder, and never more than View. The other
--    two are as they were (0040).
CREATE OR REPLACE FUNCTION folder_access_paths(p_user bigint)
    RETURNS TABLE (folder_id varchar(26), via text, list_id varchar(26), role_id varchar(26),
                   level_rank smallint)
    LANGUAGE sql STABLE
    AS $$
    SELECT p.folder_id, p.via, p.list_id, p.role_id, p.level_rank
    FROM memberships m
    JOIN folder_role_paths() p ON p.company_id = m.company_id AND p.role_id = m.role_id
    WHERE m.user_id = p_user AND m.deactivated_at IS NULL
    UNION ALL
    SELECT f.id, 'person', g.folder_id, NULL,
           (CASE g.level WHEN 'view' THEN 1 WHEN 'contribute' THEN 2 ELSE 3 END)::smallint
    FROM memberships m
    JOIN folder_grants g ON g.company_id = m.company_id AND g.user_id = m.user_id
    JOIN folders f ON f.company_id = g.company_id AND f.acl_folder_id = g.folder_id
    WHERE m.user_id = p_user AND m.deactivated_at IS NULL
    UNION ALL
    SELECT f.id, 'support', f.id, NULL, 1::smallint
    FROM support_accesses a
    JOIN support_access_folders s ON s.company_id = a.company_id AND s.access_id = a.id
    JOIN folders f ON f.company_id = s.company_id AND f.id = s.folder_id AND f.acl_folder_id = s.acl_folder_id
                  AND (s.confidential OR NOT f.confidential)
    WHERE a.staff_id = p_user AND a.state = 'open' AND a.ends_at > now()
$$;

-- 5. Outside a company: which one an access is for, while it lasts and the
--    company works with us (nobody goes in once its contract has ended). And
--    the list for our staff, of the last 30 days.
GRANT SELECT (company_id, id, staff_id, state, ends_at) ON support_accesses TO recordant_lookup;
GRANT SELECT (leaving_at) ON companies TO recordant_lookup;
CREATE POLICY support_lookup ON support_accesses
    FOR SELECT TO recordant_lookup
    USING (true);
SET LOCAL ROLE recordant_lookup;
CREATE FUNCTION support_access_of(p_user bigint, p_access varchar(26))
    RETURNS TABLE (company_id varchar(26), name text, ends_at timestamptz)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT c.id, c.name, a.ends_at FROM support_accesses a JOIN companies c ON c.id = a.company_id
    WHERE a.id = p_access AND a.staff_id = p_user AND a.state = 'open' AND a.ends_at > now()
      AND c.status = 'active' AND c.leaving_at IS NULL
$$;
REVOKE ALL ON FUNCTION support_access_of(bigint, varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION support_access_of(bigint, varchar) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

GRANT SELECT ON support_accesses TO recordant_console;
CREATE POLICY console_support ON support_accesses
    FOR SELECT TO recordant_console
    USING (true);
GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;
CREATE FUNCTION console_support() RETURNS TABLE (company text, access support_accesses)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT c.name, a FROM support_accesses a JOIN companies c ON c.id = a.company_id
    WHERE a.asked_at > now() - interval '30 days'
$$;
REVOKE ALL ON FUNCTION console_support() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION console_support() TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;

-- 6. We are told of an emergency (`src/alerts.rs`). The table has a row for each
--    thing that is wrong now, so the check costs nothing.
ALTER TABLE alerts DROP CONSTRAINT alerts_kind_check;
ALTER TABLE alerts ADD CONSTRAINT alerts_kind_check
    CHECK (kind IN ('files_wait', 'scanner_silent', 'signatures_old', 'file_changed', 'checks_late',
                    'log_changed', 'log_unchecked', 'log_not_stamped', 'security_log_waits', 'deletion_waits',
                    'company_overdue', 'mail_waits', 'queue_waits', 'job_failed', 'disk_full', 'clock_off',
                    'emergency_access'));

-- 7. A company that leaves takes all of this along. The rest is as it was
--    (0092).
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
        'support_access_folders', 'support_accesses', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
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
