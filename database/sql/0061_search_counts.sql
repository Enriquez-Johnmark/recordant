-- How search does, in counts alone (W4.7, D-067, D-205): what each company
-- searched for is kept nowhere, only how many times a day someone did, how
-- often nothing was found and how often it took long, and how much text there
-- is to search. They tell us when the triggers of D-064 hold.
--
-- squawk-ignore-file prefer-text-field
-- Ids are the framework's ULIDs, 26 characters like everywhere else.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

CREATE TABLE search_counts (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    -- In Manila.
    day date NOT NULL,
    searches bigint NOT NULL DEFAULT 0,
    found_nothing bigint NOT NULL DEFAULT 0,
    -- How many took more than half a second, and more than a second and a
    -- half, which are among the first.
    over_500_ms bigint NOT NULL DEFAULT 0,
    over_1500_ms bigint NOT NULL DEFAULT 0,
    -- The text of every page there was that night.
    text_bytes bigint CHECK (text_bytes >= 0),
    PRIMARY KEY (company_id, day),
    CHECK (found_nothing BETWEEN 0 AND searches),
    CHECK (over_500_ms BETWEEN 0 AND searches),
    CHECK (over_1500_ms BETWEEN 0 AND over_500_ms)
);
ALTER TABLE search_counts ENABLE ROW LEVEL SECURITY;
ALTER TABLE search_counts FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON search_counts TO recordant_search, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
CREATE POLICY console_reads ON search_counts FOR SELECT TO recordant_console USING (true);
GRANT SELECT, INSERT, UPDATE (searches, found_nothing, over_500_ms, over_1500_ms, text_bytes) ON search_counts TO recordant_search;
GRANT SELECT, DELETE ON search_counts TO recordant_purge;
GRANT SELECT ON search_counts TO recordant_console;

-- 1. The only two ways to write it, each inside the open company. Neither
--    takes a word of what was searched for, or who did.
GRANT CREATE ON SCHEMA public TO recordant_search;
SET LOCAL ROLE recordant_search;
CREATE FUNCTION count_search(p_day date, p_found_nothing boolean, p_ms integer) RETURNS void
    LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
    INSERT INTO search_counts AS c (company_id, day, searches, found_nothing, over_500_ms, over_1500_ms)
    VALUES (app_company_id(), p_day, 1, p_found_nothing::integer, (p_ms > 500)::integer, (p_ms > 1500)::integer)
    ON CONFLICT (company_id, day) DO UPDATE
    SET searches = c.searches + 1,
        found_nothing = c.found_nothing + excluded.found_nothing,
        over_500_ms = c.over_500_ms + excluded.over_500_ms,
        over_1500_ms = c.over_1500_ms + excluded.over_1500_ms
$$;
CREATE FUNCTION measure_text(p_day date) RETURNS void
    LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
    INSERT INTO search_counts AS c (company_id, day, text_bytes)
    SELECT app_company_id(), p_day, coalesce(sum(octet_length(p.body)), 0)
    FROM page_texts p WHERE p.company_id = app_company_id()
    ON CONFLICT (company_id, day) DO UPDATE SET text_bytes = excluded.text_bytes
$$;
REVOKE ALL ON FUNCTION count_search(date, boolean, integer), measure_text(date) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION count_search(date, boolean, integer), measure_text(date) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_search;

-- 2. For our staff console, every company's counts since a day.
GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;
CREATE FUNCTION console_search_counts(p_since date)
    RETURNS TABLE (company_id varchar(26), company text, day date, searches bigint, found_nothing bigint,
                   over_500_ms bigint, over_1500_ms bigint, text_bytes bigint)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT s.company_id, c.name, s.day, s.searches, s.found_nothing, s.over_500_ms, s.over_1500_ms, s.text_bytes
    FROM search_counts s
    JOIN companies c ON c.id = s.company_id
    WHERE s.day >= p_since
$$;
REVOKE ALL ON FUNCTION console_search_counts(date) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION console_search_counts(date) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;

-- 3. A company that left (W7.3): as in 0059, and these counts go too.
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
        'document_links', 'document_relations', 'upload_attachments', 'uploads', 'derived_files', 'original_files',
        'version_states', 'versions', 'shared_files', 'documents', 'projects', 'contact_people', 'contacts',
        'link_types', 'sensitivity_folders', 'document_type_folders', 'document_type_fields', 'document_types',
        'folder_grants', 'folders', 'invitations', 'memberships', 'roles', 'pages_read', 'search_counts'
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
        idle_minutes = NULL, project_word = NULL, project_words = NULL,
        leaving_at = coalesce(c.leaving_at, now()), deleted_at = now(), deleted_counts = v_counts
    WHERE c.id = v_company;
END
$$;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
