-- Retention (W11.1, D-014, D-236): how long the Documents of a type are kept,
-- as the company says, and which of them an admin keeps longer. Nothing is
-- ever deleted for it (D-041), and no period is ours: the presets have none.
-- squawk-ignore-file constraint-missing-not-valid, prefer-bigint-over-int
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. The rule of a type: so many years from a day, and what says so.
ALTER TABLE document_types
    ADD COLUMN keep_years integer CONSTRAINT document_types_keep_years_make_sense CHECK (keep_years BETWEEN 1 AND 100),
    ADD COLUMN keep_from text CONSTRAINT document_types_keep_from_is_known
        CHECK (keep_from IN ('document_date', 'event_date', 'expiry_date', 'project_closed')),
    ADD COLUMN keep_source text CONSTRAINT document_types_keep_source_is_tidy CHECK (text_is_tidy(keep_source, 500)),
    ADD CONSTRAINT document_types_retention_is_whole CHECK (num_nonnulls(keep_years, keep_from, keep_source) IN (0, 3));
GRANT UPDATE (keep_years, keep_from, keep_source) ON document_types TO recordant_app;

-- 2. A Document an admin keeps longer than its type says.
CREATE TABLE kept_longer (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    document_id varchar(26) NOT NULL,
    keep_until date NOT NULL CONSTRAINT kept_longer_until_makes_sense
        CHECK (keep_until BETWEEN DATE '2000-01-01' AND DATE '2100-12-31'),
    reason text NOT NULL CONSTRAINT kept_longer_reason_is_tidy CHECK (text_is_tidy(reason, 1000)),
    kept_by bigint NOT NULL REFERENCES users (id),
    kept_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, document_id),
    CONSTRAINT kept_longer_document
        FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id) ON DELETE CASCADE
);
ALTER TABLE kept_longer ENABLE ROW LEVEL SECURITY;
ALTER TABLE kept_longer FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON kept_longer TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, DELETE ON kept_longer TO recordant_purge;
GRANT SELECT, INSERT (company_id, document_id, keep_until, reason, kept_by), UPDATE (keep_until, reason, kept_by, kept_at), DELETE
    ON kept_longer TO recordant_app;
CREATE TRIGGER kept_longer_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON kept_longer
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 3. Until when each Document of a type with a rule is kept. `counted_from` is
--    empty while the day is not recorded: then nothing is over. A Project
--    counts once it and every other one of the Document are closed and say
--    when, and until then `still_open` says that nothing is missing; one that
--    was merged is the one it became (D-225), and a deleted one is not asked.
--    Whoever reads this has asked who may see the Document.
CREATE VIEW retention WITH (security_invoker = true, security_barrier = true) AS
    SELECT r.company_id, r.document_id, r.folder_id, r.trashed, r.keep_years, r.keep_from, r.keep_source, r.counted_from, r.still_open,
           k.keep_until, k.reason AS kept_longer_because, k.kept_by,
           CASE WHEN r.counted_from IS NOT NULL THEN
               greatest((r.counted_from + make_interval(years => r.keep_years))::date, k.keep_until)
           END AS kept_until
    FROM (
        SELECT d.company_id, d.id AS document_id, d.folder_id, d.trashed_at IS NOT NULL AS trashed, t.keep_years, t.keep_from, t.keep_source,
               coalesce(p.still_open, false) AS still_open,
               CASE t.keep_from
                   WHEN 'document_date' THEN d.document_date
                   WHEN 'event_date' THEN d.event_date
                   WHEN 'expiry_date' THEN d.expiry_date
                   ELSE CASE WHEN NOT p.still_open AND NOT p.no_day THEN p.last_day END
               END AS counted_from
        FROM documents d
        JOIN document_types t ON t.company_id = d.company_id AND t.id = d.document_type_id
        -- In two branches: row-level security lets no index be used for a key
        -- inside coalesce(). Nothing is read for the types that count from a
        -- day of the Document.
        LEFT JOIN LATERAL (
            SELECT bool_or(p.status <> 'closed') AS still_open, bool_or(p.ends_on IS NULL) AS no_day,
                   max(p.ends_on) AS last_day
            FROM (
                SELECT one.status, one.ends_on
                FROM document_links l JOIN projects one ON one.company_id = l.company_id AND one.id = l.project_id
                WHERE t.keep_from = 'project_closed' AND l.company_id = d.company_id AND l.document_id = d.id
                  AND one.merged_into IS NULL AND one.deleted_at IS NULL
                UNION ALL
                SELECT into_one.status, into_one.ends_on
                FROM document_links l
                JOIN projects was ON was.company_id = l.company_id AND was.id = l.project_id
                JOIN projects into_one ON into_one.company_id = was.company_id AND into_one.id = was.merged_into
                WHERE t.keep_from = 'project_closed' AND l.company_id = d.company_id AND l.document_id = d.id
                  AND into_one.deleted_at IS NULL
            ) p
        ) p ON true
        WHERE t.keep_years IS NOT NULL AND d.status = 'filed'
    ) r
    LEFT JOIN kept_longer k ON k.company_id = r.company_id AND k.document_id = r.document_id;
GRANT SELECT ON retention TO recordant_app;

-- 4. Everything of a company that left goes, this too. The rest is as it was
--    (0095).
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
        'support_access_folders', 'support_accesses', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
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
