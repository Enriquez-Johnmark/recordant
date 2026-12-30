-- The Facts AI proposes from an Official Version (W14.14, W14.15, D-263). A
-- person records each one or refuses it; until then none is a Fact.
-- Asking AI is off everywhere (W14.1), so `ai_readings` has no rows to check
-- again and nobody waits for it; a page number needs no 64 bits.
-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint, prefer-bigint-over-int
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- What it is asked for stands with the reading: `details` of an item in the
-- Inbox, or `facts` of an Official Version, whose `found` then says for which
-- Document type it looked.
ALTER TABLE ai_readings DROP CONSTRAINT ai_readings_feature_check;
ALTER TABLE ai_readings ADD CONSTRAINT ai_readings_feature_check CHECK (feature IN ('details', 'facts')) NOT VALID;
ALTER TABLE ai_readings VALIDATE CONSTRAINT ai_readings_feature_check;
-- A file that is filed at once when its checks are done is filed by the
-- worker, which then asks in the name of whoever sent it.
GRANT INSERT (company_id, version_id, feature, asked_by), UPDATE (asked_by, asked_at) ON ai_readings TO recordant_worker;
-- Which Facts it looks for (W14.13).
GRANT SELECT ON document_type_facts TO recordant_worker;
ALTER POLICY company_isolation ON document_type_facts TO recordant_app, recordant_purge, recordant_worker;

CREATE TABLE fact_proposals (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    version_id varchar(26) NOT NULL,
    page integer NOT NULL CHECK (page > 0),
    -- As `Said` in src/facts.rs says it: its name, value and days.
    said jsonb NOT NULL CONSTRAINT fact_proposals_say_something CHECK (
        jsonb_typeof(said) = 'object' AND pg_column_size(said) < 8000
        AND coalesce(said ->> 'name', '') <> '' AND coalesce(said ->> 'value', '') <> ''
        AND said ->> 'kind' IN ('text', 'date', 'amount', 'number')),
    state text NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting', 'recorded', 'refused')),
    decided_by bigint REFERENCES users (id),
    decided_at timestamptz,
    -- The Fact it became, as a person recorded it.
    fact_id varchar(26),
    proposed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    CONSTRAINT fact_proposals_of_a_version
        FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id) ON DELETE CASCADE,
    CONSTRAINT fact_proposals_fact FOREIGN KEY (company_id, fact_id) REFERENCES facts (company_id, id),
    CONSTRAINT fact_proposals_someone_decided CHECK (
        (state = 'waiting') = (decided_by IS NULL) AND (decided_by IS NULL) = (decided_at IS NULL)
        AND (state = 'recorded') = (fact_id IS NOT NULL))
);
-- The same is proposed once from a Version, and looked up by it.
CREATE UNIQUE INDEX fact_proposals_once ON fact_proposals (company_id, version_id, md5(said::text));
CREATE INDEX fact_proposals_waiting ON fact_proposals (company_id, version_id) WHERE state = 'waiting';
CREATE INDEX fact_proposals_became ON fact_proposals (company_id, fact_id) WHERE fact_id IS NOT NULL;
ALTER TABLE fact_proposals ENABLE ROW LEVEL SECURITY;
ALTER TABLE fact_proposals FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON fact_proposals TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
-- The app shows them and writes down what a person decided: never what a file
-- says (D-211).
GRANT SELECT, UPDATE (state, decided_by, decided_at, fact_id) ON fact_proposals TO recordant_app;
GRANT SELECT, INSERT (company_id, id, version_id, page, said), DELETE ON fact_proposals TO recordant_worker;
GRANT SELECT, DELETE ON fact_proposals TO recordant_purge;
CREATE TRIGGER fact_proposals_read_only_while_leaving
    BEFORE INSERT OR UPDATE OR DELETE ON fact_proposals
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- What a person decided stays decided, and is never proposed again from the
-- same Document, by whatever Version says it.
CREATE FUNCTION fact_proposals_are_decided_once() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
BEGIN
    IF OLD.state <> 'waiting' THEN
        RAISE EXCEPTION 'someone decided this proposal already' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION fact_proposals_are_decided_once() FROM PUBLIC;
CREATE TRIGGER fact_proposals_once_decided BEFORE UPDATE ON fact_proposals
    FOR EACH ROW EXECUTE FUNCTION fact_proposals_are_decided_once();
CREATE FUNCTION fact_proposals_not_again() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM versions v
        JOIN versions o ON o.company_id = v.company_id AND o.document_id = v.document_id
        JOIN fact_proposals p ON p.company_id = o.company_id AND p.version_id = o.id
        WHERE v.company_id = NEW.company_id AND v.id = NEW.version_id
          AND p.said = NEW.said AND (p.state <> 'waiting' OR p.version_id = NEW.version_id)) THEN
        RETURN NULL;
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION fact_proposals_not_again() FROM PUBLIC;
CREATE TRIGGER fact_proposals_never_again BEFORE INSERT ON fact_proposals
    FOR EACH ROW EXECUTE FUNCTION fact_proposals_not_again();

-- Those someone still has to look at: of a Version that is Official now, and
-- that no Fact recorded from it says already.
CREATE VIEW proposals_to_check WITH (security_invoker = true) AS
SELECT p.company_id, p.id, p.version_id, v.document_id, v.number, p.page, p.said, p.proposed_at
FROM fact_proposals p
JOIN versions v ON v.company_id = p.company_id AND v.id = p.version_id
JOIN version_states s ON s.company_id = p.company_id AND s.version_id = p.version_id
    AND s.state = 'official' AND s.trashed_at IS NULL
WHERE p.state = 'waiting'
  AND NOT EXISTS (
      SELECT 1 FROM fact_sources o
      JOIN facts f ON f.company_id = o.company_id AND f.id = o.fact_id
      WHERE o.company_id = p.company_id AND o.version_id = p.version_id
        AND f.held_until IS NULL AND f.emptied_at IS NULL
        AND lower(f.name) = lower(p.said ->> 'name') AND f.kind = p.said ->> 'kind'
        AND f.valid_from IS NOT DISTINCT FROM (p.said ->> 'from')::date
        AND CASE f.kind WHEN 'text' THEN f.text_value
                        WHEN 'date' THEN f.date_value::text
                        WHEN 'amount' THEN f.currency || round(f.amount_value, 2)::text
                        ELSE trim_scale(f.number_value)::text END
            = CASE f.kind WHEN 'amount' THEN (p.said ->> 'currency') || (p.said ->> 'value')
                          ELSE p.said ->> 'value' END);
GRANT SELECT ON proposals_to_check TO recordant_app;

-- A Fact that loses its words takes along what it was proposed as (W11.4).
GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;
CREATE FUNCTION fact_proposals_leave_with_the_fact() RETURNS trigger
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    DELETE FROM fact_proposals p WHERE p.company_id = NEW.company_id AND p.fact_id = NEW.id;
    RETURN NULL;
END
$$;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
CREATE TRIGGER fact_proposals_leave_with_it AFTER UPDATE OF emptied_at ON facts
    FOR EACH ROW WHEN (OLD.emptied_at IS NULL AND NEW.emptied_at IS NOT NULL)
    EXECUTE FUNCTION fact_proposals_leave_with_the_fact();
-- Only now: whoever makes a trigger needs the right to its function.
SET LOCAL ROLE recordant_purge;
REVOKE ALL ON FUNCTION fact_proposals_leave_with_the_fact() FROM PUBLIC;
RESET ROLE;

-- Everything of a company that left goes, this table too.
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
        'fact_proposals', 'ai_readings', 'ai_calls', 'ai_months', 'mail_files', 'mail_messages', 'mail_senders', 'mail_addresses', 'share_link_openings', 'share_links', 'upload_links', 'webhook_events', 'webhooks', 'connections', 'support_access_folders', 'support_accesses', 'pack_parts', 'company_packs', 'disposal_items', 'disposals', 'kept_longer', 'held_files', 'held_documents', 'hold_items', 'holds', 'activity_chain', 'activity_payloads', 'activity_log', 'fixity_checks', 'fixity_notices', 'saved_filters',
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
        idle_minutes = NULL, sign_in_provider = NULL, sign_in_organisation = NULL, project_word = NULL, project_words = NULL, share_links = 'nobody', upload_links = false, ai = false,
        leaving_at = coalesce(c.leaving_at, now()), deleted_at = now(), deleted_counts = v_counts
    WHERE c.id = v_company;
END
$$;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
