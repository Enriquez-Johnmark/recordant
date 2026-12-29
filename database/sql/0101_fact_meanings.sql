-- Search of Facts by words and by meaning (W14.18, D-246). What a Fact means
-- is a row of numbers that a model on our own server makes of its words; the
-- nearer two rows, the more alike. They say what the words say, to whoever
-- has the model: so they are the company's, and go when the words go.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- 1. One row for each Fact that is held. Its numbers are empty until the model
--    has read it, and again when what it is about gets another name.
CREATE TABLE fact_meanings (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    fact_id varchar(26) NOT NULL,
    -- The words of what it is about, to be found by.
    record_words tsvector NOT NULL,
    model text CHECK (length(model) BETWEEN 1 AND 100),
    numbers bytea CHECK (octet_length(numbers) BETWEEN 1 AND 4096),
    -- Since when it reads as it does: numbers of an earlier wording are not
    -- kept (`fact_search::read_waiting`).
    since timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (company_id, fact_id),
    CONSTRAINT fact_meanings_fact
        FOREIGN KEY (company_id, fact_id) REFERENCES facts (company_id, id) ON DELETE CASCADE,
    CONSTRAINT fact_meanings_are_of_a_model CHECK ((model IS NULL) = (numbers IS NULL))
);
CREATE INDEX fact_meanings_by_model ON fact_meanings (model, company_id);

ALTER TABLE fact_meanings ENABLE ROW LEVEL SECURITY;
ALTER TABLE fact_meanings FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON fact_meanings TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, DELETE, INSERT (company_id, fact_id, record_words), UPDATE (record_words, model, numbers, since)
    ON fact_meanings TO recordant_app;
-- An erased Contact has another name too (0077).
GRANT SELECT, DELETE, UPDATE (record_words, model, numbers, since) ON fact_meanings TO recordant_purge;

-- 2. A Fact in words, as the model reads it: "Santos Bakery: Monthly rent:
--    PHP 45,000.00". Days are left out: a search asks for one by itself.
CREATE FUNCTION fact_in_words(p_fact facts, p_record text) RETURNS text
    LANGUAGE sql STABLE PARALLEL SAFE SET search_path = public
RETURN p_record || ': ' || p_fact.name || ': ' || CASE p_fact.kind
    WHEN 'text' THEN p_fact.text_value
    WHEN 'date' THEN to_char(p_fact.date_value, 'YYYY-MM-DD')
    WHEN 'amount' THEN CASE p_fact.currency WHEN 'PHP' THEN '₱' ELSE p_fact.currency || ' ' END
        || to_char(p_fact.amount_value, 'FM999,999,999,999,990.00')
    ELSE trim_scale(p_fact.number_value)::text || coalesce(' ' || p_fact.unit, '')
END;
REVOKE ALL ON FUNCTION fact_in_words(facts, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION fact_in_words(facts, text) TO recordant_app;

-- 3. The database keeps the rows, so that no way of recording, closing or
--    erasing one can forget them.
CREATE FUNCTION fact_waits_to_be_read() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    INSERT INTO fact_meanings (company_id, fact_id, record_words)
    SELECT NEW.company_id, NEW.id, words_of(coalesce(
        (SELECT m.name FROM contacts c JOIN contacts m ON m.company_id = c.company_id AND m.id = coalesce(c.merged_into, c.id)
         WHERE c.company_id = NEW.company_id AND c.id = NEW.contact_id),
        (SELECT concat_ws(' ', m.name, m.code) FROM projects p JOIN projects m ON m.company_id = p.company_id AND m.id = coalesce(p.merged_into, p.id)
         WHERE p.company_id = NEW.company_id AND p.id = NEW.project_id)));
    RETURN NULL;
END
$$;
CREATE TRIGGER facts_wait_to_be_read AFTER INSERT ON facts
    FOR EACH ROW EXECUTE FUNCTION fact_waits_to_be_read();

CREATE FUNCTION fact_means_nothing_now() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    DELETE FROM fact_meanings m WHERE m.company_id = NEW.company_id AND m.fact_id = NEW.id;
    RETURN NULL;
END
$$;
CREATE TRIGGER facts_mean_nothing_now AFTER UPDATE ON facts
    FOR EACH ROW WHEN (NEW.held_until IS NOT NULL OR NEW.emptied_at IS NOT NULL)
    EXECUTE FUNCTION fact_means_nothing_now();

-- What it is about has another name, or was merged into another, or taken
-- out again. Those merged into it are read under its name (D-225).
CREATE FUNCTION facts_read_otherwise() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF TG_TABLE_NAME = 'contacts' THEN
        UPDATE fact_meanings m
        SET record_words = of.words, model = NULL, numbers = NULL, since = clock_timestamp()
        FROM facts f
        JOIN contacts c ON c.company_id = f.company_id AND c.id = f.contact_id
        CROSS JOIN LATERAL (
            SELECT words_of(k.name) AS words FROM contacts k
            WHERE k.company_id = c.company_id AND k.id = coalesce(c.merged_into, c.id) OFFSET 0) of
        WHERE m.company_id = f.company_id AND m.fact_id = f.id AND f.company_id = NEW.company_id
          AND (c.id = NEW.id OR c.merged_into = NEW.id);
    ELSE
        UPDATE fact_meanings m
        SET record_words = of.words, model = NULL, numbers = NULL, since = clock_timestamp()
        FROM facts f
        JOIN projects p ON p.company_id = f.company_id AND p.id = f.project_id
        CROSS JOIN LATERAL (
            SELECT words_of(concat_ws(' ', k.name, k.code)) AS words FROM projects k
            WHERE k.company_id = p.company_id AND k.id = coalesce(p.merged_into, p.id) OFFSET 0) of
        WHERE m.company_id = f.company_id AND m.fact_id = f.id AND f.company_id = NEW.company_id
          AND (p.id = NEW.id OR p.merged_into = NEW.id);
    END IF;
    RETURN NULL;
END
$$;
CREATE TRIGGER contacts_facts_read_otherwise AFTER UPDATE ON contacts
    FOR EACH ROW WHEN (OLD.name IS DISTINCT FROM NEW.name OR OLD.merged_into IS DISTINCT FROM NEW.merged_into)
    EXECUTE FUNCTION facts_read_otherwise();
CREATE TRIGGER projects_facts_read_otherwise AFTER UPDATE ON projects
    FOR EACH ROW WHEN (OLD.name IS DISTINCT FROM NEW.name OR OLD.code IS DISTINCT FROM NEW.code
                       OR OLD.merged_into IS DISTINCT FROM NEW.merged_into)
    EXECUTE FUNCTION facts_read_otherwise();
REVOKE ALL ON FUNCTION fact_waits_to_be_read(), fact_means_nothing_now(), facts_read_otherwise() FROM PUBLIC;

-- 4. Those that are held already.
ALTER TABLE facts NO FORCE ROW LEVEL SECURITY;
ALTER TABLE contacts NO FORCE ROW LEVEL SECURITY;
ALTER TABLE projects NO FORCE ROW LEVEL SECURITY;
ALTER TABLE fact_meanings NO FORCE ROW LEVEL SECURITY;
INSERT INTO fact_meanings (company_id, fact_id, record_words)
SELECT f.company_id, f.id, words_of(coalesce(k.name, concat_ws(' ', o.name, o.code)))
FROM facts f
LEFT JOIN contacts c ON c.company_id = f.company_id AND c.id = f.contact_id
LEFT JOIN contacts k ON k.company_id = c.company_id AND k.id = coalesce(c.merged_into, c.id)
LEFT JOIN projects p ON p.company_id = f.company_id AND p.id = f.project_id
LEFT JOIN projects o ON o.company_id = p.company_id AND o.id = coalesce(p.merged_into, p.id)
WHERE f.held_until IS NULL AND f.emptied_at IS NULL;
ALTER TABLE facts FORCE ROW LEVEL SECURITY;
ALTER TABLE contacts FORCE ROW LEVEL SECURITY;
ALTER TABLE projects FORCE ROW LEVEL SECURITY;
ALTER TABLE fact_meanings FORCE ROW LEVEL SECURITY;

-- 5. The companies with Facts that this model has not read, and nothing of
--    which: for the command that has them read every minute.
GRANT SELECT (company_id, model) ON fact_meanings TO recordant_console;
CREATE POLICY console_counts ON fact_meanings FOR SELECT TO recordant_console USING (true);
GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;
CREATE FUNCTION companies_with_facts_to_read(p_model text) RETURNS SETOF varchar(26)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    -- In this form each part is looked up in the index.
    SELECT DISTINCT m.company_id FROM fact_meanings m
    WHERE m.model IS NULL OR m.model < p_model OR m.model > p_model
$$;
REVOKE ALL ON FUNCTION companies_with_facts_to_read(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION companies_with_facts_to_read(text) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;

-- 6. A company that leaves takes them along (D-200).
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
        'webhook_events', 'webhooks', 'connections', 'support_access_folders', 'support_accesses', 'pack_parts', 'company_packs', 'disposal_items', 'disposals', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
        'fact_meanings', 'fact_sources', 'facts', 'record_checklists', 'checklist_types', 'checklists', 'document_links', 'document_relations', 'upload_attachments', 'import_files', 'imports', 'uploads', 'document_requests', 'derived_files', 'original_files',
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
