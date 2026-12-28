-- Facts (W14.12, D-130, D-222, ADR 0009): what the company's Documents say of
-- a Contact or a Project, such as "Monthly rent: PHP 55,000 from 1 June 2025".
-- A Fact has two times: when it was true, and when Recordant held it as true.
-- Its words never change. It is ended once, and names what replaced it.

-- squawk-ignore-file prefer-bigint-over-int, constraint-missing-not-valid, ban-drop-constraint
-- A page is counted as in page_texts. The check on deletions_due makes room
-- for one more kind; an entry waits there a minute, so the table is small.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

CREATE EXTENSION IF NOT EXISTS btree_gist;

CREATE TABLE facts (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    contact_id varchar(26),
    project_id varchar(26),
    name text NOT NULL,
    kind text NOT NULL CHECK (kind IN ('text', 'date', 'amount', 'number')),
    text_value text,
    date_value date,
    amount_value numeric,
    currency text,
    number_value numeric,
    unit text,
    -- When it was true: from the first day until, and not on, the other. Not
    -- known when empty.
    valid_from date,
    valid_to date,
    -- Whoever recorded it said that others by the same name are true at the
    -- same time, as with two owners of one lot.
    beside_others boolean NOT NULL DEFAULT false,
    -- When Recordant held it as true. The database gives both times.
    recorded_by bigint NOT NULL REFERENCES users (id),
    recorded_at timestamptz NOT NULL DEFAULT now(),
    held_until timestamptz,
    closed_as text CHECK (closed_as IN ('ended', 'succeeded', 'corrected', 'retracted')),
    closed_by bigint REFERENCES users (id),
    replaced_by varchar(26),
    -- One of its sources, so that none is without: a reference, which is
    -- looked at when everything is there (below).
    source_version_id varchar(26),
    source_page integer,
    -- Its words went with its last source, or were erased.
    emptied_at timestamptz,
    words tsvector NOT NULL GENERATED ALWAYS AS (
        words_of(name || ' ' || coalesce(text_value, '') || ' ' || coalesce(unit, ''))) STORED,
    PRIMARY KEY (company_id, id),
    CONSTRAINT facts_are_about_one CHECK (num_nonnulls(contact_id, project_id) = 1),
    -- A deleted Contact or Project keeps its row (0038, 0039), and its Facts.
    CONSTRAINT facts_contact FOREIGN KEY (company_id, contact_id) REFERENCES contacts (company_id, id),
    CONSTRAINT facts_project FOREIGN KEY (company_id, project_id) REFERENCES projects (company_id, id),
    CONSTRAINT facts_replacement FOREIGN KEY (company_id, replaced_by) REFERENCES facts (company_id, id),
    CONSTRAINT facts_name_is_tidy CHECK (text_is_tidy(name, 100)),
    CONSTRAINT facts_say_one_thing CHECK (
        CASE WHEN emptied_at IS NOT NULL
            THEN name = 'Removed Fact' AND num_nonnulls(text_value, date_value, amount_value, currency, number_value, unit) = 0
            ELSE num_nonnulls(text_value, date_value, amount_value, number_value) = 1
                AND CASE kind
                    WHEN 'text' THEN text_value IS NOT NULL
                    WHEN 'date' THEN date_value IS NOT NULL
                    WHEN 'amount' THEN amount_value IS NOT NULL
                    ELSE number_value IS NOT NULL
                END
        END),
    CONSTRAINT facts_text_is_tidy CHECK (text_is_tidy(text_value, 500)),
    CONSTRAINT facts_amount_is_exact CHECK (amount_value = round(amount_value, 2) AND abs(amount_value) < 1000000000000000),
    CONSTRAINT facts_amount_has_a_currency CHECK ((amount_value IS NULL) = (currency IS NULL)),
    CONSTRAINT facts_currency_is_known
        CHECK (currency IN ('PHP', 'USD', 'EUR', 'JPY', 'SGD', 'HKD', 'CNY', 'AUD', 'GBP')),
    CONSTRAINT facts_number_is_exact CHECK (number_value = round(number_value, 6) AND abs(number_value) < 1000000000000000),
    CONSTRAINT facts_unit_is_of_a_number CHECK (unit IS NULL OR (number_value IS NOT NULL AND text_is_tidy(unit, 30))),
    CONSTRAINT facts_begin_before_they_end CHECK (valid_from < valid_to),
    CONSTRAINT facts_closed_whole CHECK (
        num_nonnulls(held_until, closed_as, closed_by) IN (0, 3)
        AND (replaced_by IS NOT NULL) = (coalesce(closed_as, 'retracted') <> 'retracted')),
    CONSTRAINT facts_have_a_source CHECK (
        num_nonnulls(source_version_id, source_page) = 2
        OR (emptied_at IS NOT NULL AND num_nonnulls(source_version_id, source_page) = 0)),
    -- One value at a time (D-040): two of one name about one Contact or
    -- Project never overlap, unless someone said that both are true.
    CONSTRAINT facts_one_value_at_a_time EXCLUDE USING gist (
        company_id WITH =, coalesce(contact_id, project_id) WITH =, lower(name) WITH =,
        daterange(valid_from, valid_to) WITH &&)
        WHERE (held_until IS NULL AND emptied_at IS NULL AND NOT beside_others)
        DEFERRABLE INITIALLY IMMEDIATE
);
CREATE INDEX facts_by_contact ON facts (company_id, contact_id) WHERE contact_id IS NOT NULL;
CREATE INDEX facts_by_project ON facts (company_id, project_id) WHERE project_id IS NOT NULL;
CREATE INDEX facts_by_replacement ON facts (company_id, replaced_by) WHERE replaced_by IS NOT NULL;

-- Where a Fact is said: a page of a Version. The same Fact said again adds
-- a source.
CREATE TABLE fact_sources (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    fact_id varchar(26) NOT NULL,
    version_id varchar(26) NOT NULL,
    page integer NOT NULL CHECK (page BETWEEN 1 AND 100000),
    added_by bigint NOT NULL REFERENCES users (id),
    added_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, fact_id, version_id, page),
    CONSTRAINT fact_sources_fact FOREIGN KEY (company_id, fact_id) REFERENCES facts (company_id, id),
    -- A permanent delete takes them with the Version (D-155).
    CONSTRAINT fact_sources_version
        FOREIGN KEY (company_id, version_id) REFERENCES versions (company_id, id) ON DELETE CASCADE
);
-- It waits for the commit, when no company is set any more: only a reference
-- can, for PostgreSQL looks at those as the table's owner (D-149).
ALTER TABLE facts ADD CONSTRAINT facts_source
    FOREIGN KEY (company_id, id, source_version_id, source_page)
    REFERENCES fact_sources (company_id, fact_id, version_id, page) DEFERRABLE INITIALLY DEFERRED;
CREATE INDEX fact_sources_by_version ON fact_sources (company_id, version_id);

ALTER TABLE facts ENABLE ROW LEVEL SECURITY;
ALTER TABLE facts FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON facts TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
ALTER TABLE fact_sources ENABLE ROW LEVEL SECURITY;
ALTER TABLE fact_sources FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON fact_sources TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT ON facts, fact_sources TO recordant_app, recordant_purge;
GRANT INSERT (company_id, id, contact_id, project_id, name, kind, text_value, date_value, amount_value, currency,
              number_value, unit, valid_from, valid_to, beside_others, recorded_by, source_version_id, source_page)
    ON facts TO recordant_app;
GRANT UPDATE (held_until, closed_as, closed_by, replaced_by) ON facts TO recordant_app;
GRANT INSERT (company_id, fact_id, version_id, page, added_by) ON fact_sources TO recordant_app;
GRANT UPDATE (name, text_value, date_value, amount_value, currency, number_value, unit, emptied_at,
              source_version_id, source_page), DELETE
    ON facts TO recordant_purge;
GRANT DELETE ON fact_sources TO recordant_purge;

CREATE TRIGGER facts_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON facts
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();
CREATE TRIGGER fact_sources_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON fact_sources
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 1. A Fact is closed once, or emptied, and nothing else of it changes.
CREATE FUNCTION fact_changes_once() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
DECLARE
    v_wanted facts;
BEGIN
    v_wanted := OLD;
    IF NEW.emptied_at IS NOT NULL AND OLD.emptied_at IS NULL THEN
        v_wanted.name := 'Removed Fact';
        v_wanted.text_value := NULL;
        v_wanted.date_value := NULL;
        v_wanted.amount_value := NULL;
        v_wanted.currency := NULL;
        v_wanted.number_value := NULL;
        v_wanted.unit := NULL;
        v_wanted.emptied_at := NEW.emptied_at;
    ELSIF NEW.held_until IS NOT NULL AND OLD.held_until IS NULL AND OLD.emptied_at IS NULL THEN
        NEW.held_until := now();
        v_wanted.held_until := NEW.held_until;
        v_wanted.closed_as := NEW.closed_as;
        v_wanted.closed_by := NEW.closed_by;
        v_wanted.replaced_by := NEW.replaced_by;
        IF NEW.replaced_by IS NOT NULL AND NOT EXISTS (
            SELECT 1 FROM facts f
            WHERE f.company_id = NEW.company_id AND f.id = NEW.replaced_by AND f.id <> NEW.id AND f.held_until IS NULL
              AND f.contact_id IS NOT DISTINCT FROM NEW.contact_id AND f.project_id IS NOT DISTINCT FROM NEW.project_id) THEN
            RAISE EXCEPTION 'a Fact is replaced by one that is held, about the same Contact or Project'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
    END IF;
    -- Another source takes the place of one that is gone.
    IF NOT EXISTS (
        SELECT 1 FROM fact_sources s
        WHERE s.company_id = OLD.company_id AND s.fact_id = OLD.id AND s.version_id = OLD.source_version_id
          AND s.page = OLD.source_page) THEN
        v_wanted.source_version_id := NEW.source_version_id;
        v_wanted.source_page := NEW.source_page;
    END IF;
    -- Its words are worked out after this trigger.
    v_wanted.words := NEW.words;
    IF NEW IS DISTINCT FROM v_wanted THEN
        RAISE EXCEPTION 'a Fact is never edited: it is closed once, and another is recorded'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER facts_change_once BEFORE UPDATE ON facts
    FOR EACH ROW EXECUTE FUNCTION fact_changes_once();

-- 2. One is recorded as held, now.
CREATE FUNCTION fact_begins_held() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
BEGIN
    IF NEW.held_until IS NOT NULL OR NEW.emptied_at IS NOT NULL THEN
        RAISE EXCEPTION 'a Fact is recorded as held'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    NEW.recorded_at := now();
    RETURN NEW;
END
$$;
CREATE TRIGGER facts_begin_held BEFORE INSERT ON facts
    FOR EACH ROW EXECUTE FUNCTION fact_begins_held();

-- 3. A source is a page of a Version that is Official at that moment (D-038)
--    and not in Trash. What replaces a Fact may rest on the same page, also
--    when another Version is Official by now. The Fact is held, so that its
--    words do not go with another source at the same moment (5).
CREATE FUNCTION fact_source_is_official() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
DECLARE
    gone_at timestamptz;
BEGIN
    SELECT f.emptied_at INTO gone_at FROM facts f
    WHERE f.company_id = NEW.company_id AND f.id = NEW.fact_id FOR NO KEY UPDATE;
    IF gone_at IS NOT NULL THEN
        RAISE EXCEPTION 'the words of this Fact are gone'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM version_states s
        JOIN documents d ON d.company_id = s.company_id AND d.id = s.document_id
        WHERE s.company_id = NEW.company_id AND s.version_id = NEW.version_id AND s.state = 'official'
          AND s.trashed_at IS NULL AND d.trashed_at IS NULL
    ) AND NOT EXISTS (
        SELECT 1 FROM fact_sources o
        JOIN facts was ON was.company_id = o.company_id AND was.id = o.fact_id
        JOIN facts f ON f.company_id = o.company_id AND f.id = NEW.fact_id
        WHERE o.company_id = NEW.company_id AND o.version_id = NEW.version_id AND o.page = NEW.page
          AND was.id <> f.id AND lower(was.name) = lower(f.name)
          AND coalesce(was.contact_id, was.project_id) = coalesce(f.contact_id, f.project_id)
    ) THEN
        RAISE EXCEPTION 'only an Official Version is a source of a Fact'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF EXISTS (SELECT 1 FROM version_texts t
               WHERE t.company_id = NEW.company_id AND t.version_id = NEW.version_id AND NEW.page > greatest(t.pages, 1)) THEN
        RAISE EXCEPTION 'the Version has no such page'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER fact_sources_are_official BEFORE INSERT ON fact_sources
    FOR EACH ROW EXECUTE FUNCTION fact_source_is_official();
REVOKE ALL ON FUNCTION fact_changes_once(), fact_begins_held(), fact_source_is_official() FROM PUBLIC;

-- 4. The ledger outside the database has an erased Fact too, so that a
--    restore from backup erases it again (W7.4, D-199).
ALTER TABLE deletions_due DROP CONSTRAINT deletions_due_kind_check;
ALTER TABLE deletions_due ADD CONSTRAINT deletions_due_kind_check
    CHECK (kind IN ('document', 'version', 'company', 'contact', 'entry', 'fact'));

GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;

-- 5. Facts leave with their Documents (F14.26): one whose last source is gone
--    keeps its place and its dates, and loses what it said.
CREATE FUNCTION empty_facts(p_facts varchar(26)[]) RETURNS void
    LANGUAGE sql VOLATILE SET search_path = public
    AS $$
    UPDATE facts f
    SET name = 'Removed Fact', text_value = NULL, date_value = NULL, amount_value = NULL, currency = NULL,
        number_value = NULL, unit = NULL, emptied_at = now()
    WHERE f.company_id = app_company_id() AND f.id = ANY (p_facts) AND f.emptied_at IS NULL
$$;
CREATE FUNCTION facts_leave_with_their_sources() RETURNS trigger
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    -- Whoever adds a source at the same moment is waited for, and then seen.
    PERFORM 1 FROM facts f
    WHERE f.company_id = app_company_id() AND f.id IN (SELECT g.fact_id FROM gone g)
    ORDER BY f.id FOR NO KEY UPDATE;
    PERFORM empty_facts(ARRAY(
        SELECT DISTINCT g.fact_id FROM gone g
        WHERE NOT EXISTS (SELECT 1 FROM fact_sources s WHERE s.company_id = g.company_id AND s.fact_id = g.fact_id)));
    UPDATE facts f
    SET source_version_id = o.version_id, source_page = o.page
    FROM (SELECT DISTINCT g.company_id, g.fact_id FROM gone g) g
    LEFT JOIN LATERAL (
        SELECT s.version_id, s.page FROM fact_sources s
        WHERE s.company_id = g.company_id AND s.fact_id = g.fact_id
        ORDER BY s.version_id, s.page LIMIT 1) o ON true
    WHERE f.company_id = g.company_id AND f.id = g.fact_id AND f.source_version_id IS NOT NULL
      AND NOT EXISTS (
        SELECT 1 FROM fact_sources s
        WHERE s.company_id = f.company_id AND s.fact_id = f.id AND s.version_id = f.source_version_id
          AND s.page = f.source_page);
    RETURN NULL;
END
$$;

-- 6. Erase a Fact of the current company, with what the Activity log says of
--    it.
CREATE FUNCTION erase_fact(p_fact varchar(26)) RETURNS void
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    PERFORM erasure_is_kept('fact', ARRAY[p_fact]);
    PERFORM empty_facts(ARRAY[p_fact]);
    PERFORM blank_payloads(ARRAY(
        SELECT l.id FROM activity_log l
        JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
        WHERE l.company_id = app_company_id() AND l.action LIKE 'version.fact\_%' AND p.payload ->> 'fact_id' = p_fact));
END
$$;

-- 7. A Contact is erased with the Facts about it. The rest is as it was (0069).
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

REVOKE ALL ON FUNCTION empty_facts(varchar[]), erase_fact(varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION erase_fact(varchar) TO recordant_app;

-- 8. A company that leaves takes them along. The rest is as it was (0076).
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

CREATE TRIGGER facts_leave_with_their_sources AFTER DELETE ON fact_sources
    REFERENCING OLD TABLE AS gone
    FOR EACH STATEMENT EXECUTE FUNCTION facts_leave_with_their_sources();
-- Only now: whoever makes a trigger needs the right to its function.
SET LOCAL ROLE recordant_purge;
REVOKE ALL ON FUNCTION facts_leave_with_their_sources() FROM PUBLIC;
RESET ROLE;
