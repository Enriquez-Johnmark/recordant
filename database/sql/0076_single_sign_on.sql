-- Single sign-on (W15.8, D-221): signing in with a Google or Microsoft
-- account in place of the password, and a company that requires it.
--
-- `companies` has one row for each client, so its checks are quick.
-- squawk-ignore-file constraint-missing-not-valid
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '60s';

-- 1. The Google and Microsoft accounts that sign people in. They belong to a
--    person, not a company, as their passkeys do (0011), so row-level
--    security shows them in the same way. `subject` is the provider's own id
--    of the account, which stays when its address changes.
CREATE TABLE sign_in_accounts (
    user_id bigint NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    provider text NOT NULL CHECK (provider IN ('google', 'microsoft')),
    subject text NOT NULL CHECK (length(subject) BETWEEN 1 AND 255),
    created_at timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (provider, subject),
    CONSTRAINT sign_in_accounts_one_per_provider UNIQUE (user_id, provider)
);
ALTER TABLE sign_in_accounts ENABLE ROW LEVEL SECURITY;
ALTER TABLE sign_in_accounts FORCE ROW LEVEL SECURITY;
CREATE POLICY sign_in_accounts_by_person ON sign_in_accounts TO recordant_app
    USING (app_user_visible(user_id))
    WITH CHECK (app_user_visible(user_id));
GRANT SELECT, INSERT, UPDATE (last_used_at), DELETE ON sign_in_accounts TO recordant_app;

-- 2. What a company requires: the provider and the organisation there, as the
--    provider names it (a Google Workspace domain, a Microsoft tenant).
ALTER TABLE companies
    ADD COLUMN sign_in_provider text,
    ADD COLUMN sign_in_organisation text,
    ADD CONSTRAINT companies_sign_in_provider CHECK (sign_in_provider IN ('google', 'microsoft')),
    ADD CONSTRAINT companies_sign_in_organisation CHECK (length(sign_in_organisation) BETWEEN 1 AND 255),
    ADD CONSTRAINT companies_sign_in_is_whole
        CHECK ((sign_in_provider IS NULL) = (sign_in_organisation IS NULL));
GRANT UPDATE (sign_in_provider, sign_in_organisation) ON companies TO recordant_app;

-- 3. The person's active companies with what each requires, read before any
--    company is set: in the order of user_company_ids().
GRANT SELECT (sign_in_provider, sign_in_organisation) ON companies TO recordant_lookup;
GRANT CREATE ON SCHEMA public TO recordant_lookup;
SET LOCAL ROLE recordant_lookup;
CREATE FUNCTION user_company_sign_in(p_user_id bigint)
    RETURNS TABLE (company_id varchar(26), name text, provider text, organisation text)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT c.id, c.name, c.sign_in_provider, c.sign_in_organisation
    FROM memberships m
    JOIN companies c ON c.id = m.company_id
    WHERE m.user_id = p_user_id AND m.deactivated_at IS NULL AND c.status = 'active'
    ORDER BY m.last_used_at DESC NULLS LAST, m.company_id
$$;
REVOKE ALL ON FUNCTION user_company_sign_in(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION user_company_sign_in(bigint) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_lookup;

-- 4. A company that has left keeps no word of where its people had their
--    accounts. The rest is as in 0075.
GRANT UPDATE (sign_in_provider, sign_in_organisation) ON companies TO recordant_purge;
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
        'document_links', 'document_relations', 'upload_attachments', 'import_files', 'imports', 'uploads', 'derived_files', 'original_files',
        'version_states', 'versions', 'shared_files', 'documents', 'projects', 'contact_people', 'contacts',
        'link_types', 'sensitivity_folders', 'document_type_folders', 'document_type_fields', 'document_types',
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
