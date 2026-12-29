-- The client portal (W12.2, D-250): people outside the company, the Folders
-- opened to them, and requests they can answer.
--
-- squawk-ignore-file constraint-missing-not-valid, require-concurrent-index-creation, ban-drop-constraint, ban-drop-not-null
-- What is checked at once is a column added here, empty in every row; the
-- others are checked in 0108. That whoever is asked may be outside loosens a
-- rule, so no row can be wrong.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. Someone outside is no member: no role, no ability, nothing in
--    memberships. Like an invitation, they are kept once their access ended:
--    the log and the requests name them.
CREATE TABLE outside_people (
    company_id  varchar(26) NOT NULL REFERENCES companies (id),
    id          varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    email       text NOT NULL
                CHECK (email = lower(btrim(email)) AND length(email) BETWEEN 3 AND 255 AND position('@' IN email) > 1),
    name        text NOT NULL CONSTRAINT outside_people_name_is_tidy CHECK (text_is_tidy(name, 255)),
    -- Of the link in the email, until it is used.
    token_hash  text UNIQUE CHECK (token_hash ~ '^[0-9a-f]{64}$'),
    invited_by  bigint NOT NULL REFERENCES users (id),
    sent_at     timestamptz NOT NULL,
    expires_at  timestamptz NOT NULL,
    accepted_at timestamptz,
    user_id     bigint REFERENCES users (id),
    ended_at    timestamptz,
    ended_by    bigint REFERENCES users (id),
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT outside_people_expire_later CHECK (expires_at > sent_at),
    CONSTRAINT outside_people_accept_as_someone CHECK ((accepted_at IS NULL) = (user_id IS NULL)),
    CONSTRAINT outside_people_links_work_once CHECK ((token_hash IS NOT NULL) = (accepted_at IS NULL AND ended_at IS NULL)),
    CONSTRAINT outside_people_end_at_a_time CHECK (ended_by IS NULL OR ended_at IS NOT NULL)
);
CREATE UNIQUE INDEX outside_people_one_per_address ON outside_people (company_id, email) WHERE ended_at IS NULL;
CREATE UNIQUE INDEX outside_people_one_per_account ON outside_people (company_id, user_id) WHERE ended_at IS NULL;
CREATE INDEX outside_people_by_user ON outside_people (user_id) WHERE user_id IS NOT NULL;

-- Access that ended is never given back: they are invited again.
CREATE FUNCTION keep_outside_people_ended() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF OLD.ended_at IS NOT NULL AND (NEW.ended_at, NEW.user_id) IS DISTINCT FROM (OLD.ended_at, OLD.user_id)
       OR OLD.user_id IS NOT NULL AND NEW.user_id IS DISTINCT FROM OLD.user_id THEN
        RAISE EXCEPTION 'the access of someone outside ends once, and is of one account'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER outside_people_stay_ended BEFORE UPDATE ON outside_people
    FOR EACH ROW EXECUTE FUNCTION keep_outside_people_ended();

-- 2. A Folder with a list of its own, opened to someone outside: they see it
--    and the Folders inside it that have no list of their own.
CREATE TABLE outside_folders (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    folder_id  varchar(26) NOT NULL,
    person_id  varchar(26) NOT NULL,
    downloads  boolean NOT NULL,
    opened_by  bigint NOT NULL REFERENCES users (id),
    opened_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, folder_id, person_id),
    CONSTRAINT outside_folders_folder FOREIGN KEY (company_id, folder_id) REFERENCES folders (company_id, id) ON DELETE CASCADE,
    CONSTRAINT outside_folders_person FOREIGN KEY (company_id, person_id) REFERENCES outside_people (company_id, id)
);
CREATE INDEX outside_folders_by_person ON outside_folders (company_id, person_id);

CREATE FUNCTION open_no_closed_folder_outside() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    -- Held, so that it is not marked Confidential at the same moment.
    PERFORM 1 FROM folders f
    WHERE f.company_id = NEW.company_id AND f.id = NEW.folder_id AND f.acl_folder_id = f.id AND NOT f.confidential
    FOR SHARE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'only a Folder with a list of its own that is not Confidential is opened to someone outside'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM outside_people p
                   WHERE p.company_id = NEW.company_id AND p.id = NEW.person_id AND p.ended_at IS NULL) THEN
        RAISE EXCEPTION 'nothing is opened to someone whose access ended'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER outside_folders_are_open BEFORE INSERT OR UPDATE ON outside_folders
    FOR EACH ROW EXECUTE FUNCTION open_no_closed_folder_outside();

-- One that becomes Confidential, or loses its list, is closed to them for
-- good: taking the mark away again opens nothing.
CREATE FUNCTION close_folders_outside() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    DELETE FROM outside_folders o WHERE o.company_id = NEW.company_id AND o.folder_id = NEW.id;
    RETURN NULL;
END
$$;
CREATE TRIGGER folders_close_outside AFTER UPDATE ON folders
    FOR EACH ROW WHEN (NEW.confidential OR NEW.acl_folder_id <> NEW.id)
    EXECUTE FUNCTION close_folders_outside();
REVOKE ALL ON FUNCTION keep_outside_people_ended(), open_no_closed_folder_outside(), close_folders_outside() FROM PUBLIC;

DO $$
DECLARE
    v_table text;
BEGIN
    FOREACH v_table IN ARRAY ARRAY['outside_people', 'outside_folders'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', v_table);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', v_table);
        EXECUTE format('CREATE POLICY company_isolation ON %I TO recordant_app, recordant_worker, recordant_purge
                        USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id())', v_table);
        EXECUTE format('CREATE TRIGGER %I BEFORE INSERT OR UPDATE OR DELETE ON %I
                        FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving()', v_table || '_read_only_while_leaving', v_table);
    END LOOP;
END
$$;
GRANT SELECT, INSERT (company_id, id, email, name, token_hash, invited_by, sent_at, expires_at),
      UPDATE (name, token_hash, sent_at, expires_at, accepted_at, user_id, ended_at, ended_by)
    ON outside_people TO recordant_app;
GRANT SELECT, INSERT (company_id, folder_id, person_id, downloads, opened_by), UPDATE (downloads, opened_by, opened_at), DELETE
    ON outside_folders TO recordant_app;
GRANT SELECT (company_id, id, user_id, ended_at) ON outside_people TO recordant_worker;
GRANT SELECT (company_id, folder_id, person_id) ON outside_folders TO recordant_worker;
GRANT SELECT, DELETE ON outside_people TO recordant_purge;
GRANT SELECT, DELETE ON outside_folders TO recordant_purge;

-- 3. Who someone is to this company from outside, while their access lasts.
--    Whoever works in the company is nobody from outside it.
CREATE FUNCTION outside_now(p_user bigint) RETURNS TABLE (company_id varchar(26), person_id varchar(26))
    LANGUAGE sql STABLE SECURITY INVOKER SET search_path = public
    AS $$
    SELECT p.company_id, p.id FROM outside_people p
    WHERE p.company_id = app_company_id() AND p.user_id = p_user AND p.ended_at IS NULL
      AND NOT EXISTS (SELECT 1 FROM memberships m
                      WHERE m.company_id = p.company_id AND m.user_id = p_user AND m.deactivated_at IS NULL)
$$;
REVOKE ALL ON FUNCTION outside_now(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION outside_now(bigint) TO recordant_app, recordant_worker;

--    It is one more way into a Folder, and never more than View. The other
--    three are as they were (0094).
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
    UNION ALL
    SELECT f.id, 'outside', o.folder_id, NULL, 1::smallint
    FROM outside_now(p_user) n
    JOIN outside_folders o ON o.company_id = n.company_id AND o.person_id = n.person_id
    JOIN folders f ON f.company_id = o.company_id AND f.acl_folder_id = o.folder_id AND NOT f.confidential
$$;

-- 4. Which companies someone has a portal of, and whose link a token is,
--    before any company is set. A company that is suspended or leaving has
--    none.
GRANT SELECT (company_id, user_id, token_hash, ended_at) ON outside_people TO recordant_lookup;
CREATE POLICY outside_lookup ON outside_people FOR SELECT TO recordant_lookup USING (true);
GRANT CREATE ON SCHEMA public TO recordant_lookup;
SET LOCAL ROLE recordant_lookup;
CREATE FUNCTION portal_companies(p_user bigint) RETURNS TABLE (company_id varchar(26), name text)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT c.id, c.name
    FROM outside_people p
    JOIN companies c ON c.id = p.company_id
    WHERE p.user_id = p_user AND p.ended_at IS NULL AND c.status = 'active' AND c.leaving_at IS NULL
      AND NOT EXISTS (SELECT 1 FROM memberships m
                      WHERE m.company_id = p.company_id AND m.user_id = p_user AND m.deactivated_at IS NULL)
    ORDER BY lower(c.name), c.id
$$;
CREATE FUNCTION portal_invitation_company(p_token_hash text) RETURNS varchar(26)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT c.id FROM outside_people p
    JOIN companies c ON c.id = p.company_id
    WHERE p.token_hash = p_token_hash AND p.ended_at IS NULL AND c.status = 'active' AND c.leaving_at IS NULL
$$;
REVOKE ALL ON FUNCTION portal_companies(bigint), portal_invitation_company(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION portal_companies(bigint), portal_invitation_company(text) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

-- 5. A request is of one person: a member, or someone outside.
ALTER TABLE document_requests
    ADD COLUMN asked_outside varchar(26),
    ALTER COLUMN asked_of DROP NOT NULL,
    ADD CONSTRAINT document_requests_asked_outside
        FOREIGN KEY (company_id, asked_outside) REFERENCES outside_people (company_id, id) NOT VALID,
    ADD CONSTRAINT document_requests_are_of_one CHECK (num_nonnulls(asked_of, asked_outside) = 1) NOT VALID;
CREATE INDEX document_requests_by_asked_outside ON document_requests (company_id, asked_outside) WHERE asked_outside IS NOT NULL;
GRANT INSERT (asked_outside) ON document_requests TO recordant_app;

-- 6. What they send arrives by a way of its own; sent_from is who, by the id
--    in outside_people, so that a name is in one place.
ALTER TABLE uploads
    DROP CONSTRAINT uploads_channel_check,
    ADD CONSTRAINT uploads_channel_check
        CHECK (channel IN ('person', 'template', 'import', 'connection', 'portal')) NOT VALID;
CREATE INDEX uploads_by_portal_sender ON uploads (company_id, sent_from, created_at) WHERE channel = 'portal';
ALTER TABLE versions
    DROP CONSTRAINT versions_channel_check,
    ADD CONSTRAINT versions_channel_check
        CHECK (channel IN ('person', 'template', 'import', 'connection', 'portal')) NOT VALID;

-- 7. Everything of a company that left goes, these two tables too.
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
        idle_minutes = NULL, sign_in_provider = NULL, sign_in_organisation = NULL, project_word = NULL, project_words = NULL, share_links = 'nobody',
        leaving_at = coalesce(c.leaving_at, now()), deleted_at = now(), deleted_counts = v_counts
    WHERE c.id = v_company;
END
$$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
