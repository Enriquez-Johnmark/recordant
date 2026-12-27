-- Every permanent delete is also kept outside the database (W7.4, D-084,
-- D-199), so that a restore from backup never brings back what was deleted.
-- An entry waits here, written in the transaction that deletes, until its
-- copy is kept. The database refuses a delete without one, whoever asks.
SET LOCAL lock_timeout = '5s';

CREATE TABLE deletions_due (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id         varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    kind       text NOT NULL CHECK (kind IN ('document', 'version')),
    item_id    varchar(26) NOT NULL CHECK (item_id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    category   text NOT NULL CHECK (category IN ('clean_up', 'disposal', 'erasure')),
    deleted_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id)
);
CREATE INDEX deletions_due_item ON deletions_due (company_id, item_id);
ALTER TABLE deletions_due ENABLE ROW LEVEL SECURITY;
ALTER TABLE deletions_due FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON deletions_due TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
CREATE POLICY copied ON deletions_due TO recordant_copy USING (true);
GRANT INSERT (company_id, id, kind, item_id, category) ON deletions_due TO recordant_app;
GRANT SELECT ON deletions_due TO recordant_purge;
GRANT SELECT, DELETE ON deletions_due TO recordant_copy;

-- A Version may also go with its whole Document.
CREATE FUNCTION deletion_is_kept() RETURNS trigger
    LANGUAGE plpgsql SECURITY INVOKER SET search_path = public
    AS $$
DECLARE
    v_items text[] := CASE TG_TABLE_NAME
        WHEN 'versions' THEN ARRAY[OLD.id, to_jsonb(OLD) ->> 'document_id'] ELSE ARRAY[OLD.id::text] END;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM deletions_due d
                   WHERE d.company_id = OLD.company_id AND d.item_id = ANY (v_items)) THEN
        RAISE EXCEPTION 'a permanent delete is kept outside the database too'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN OLD;
END
$$;
REVOKE ALL ON FUNCTION deletion_is_kept() FROM PUBLIC;
CREATE TRIGGER documents_deletion_is_kept BEFORE DELETE ON documents
    FOR EACH ROW EXECUTE FUNCTION deletion_is_kept();
CREATE TRIGGER versions_deletion_is_kept BEFORE DELETE ON versions
    FOR EACH ROW EXECUTE FUNCTION deletion_is_kept();

GRANT CREATE ON SCHEMA public TO recordant_copy;
SET LOCAL ROLE recordant_copy;

-- The oldest that have no copy yet, of every company.
CREATE FUNCTION deletions_to_copy()
    RETURNS TABLE (company_id varchar(26), id varchar(26), kind text, item_id varchar(26), category text,
                   deleted_at timestamptz)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT d.company_id, d.id, d.kind, d.item_id, d.category, d.deleted_at
    FROM deletions_due d ORDER BY d.deleted_at, d.id LIMIT 100
$$;
REVOKE ALL ON FUNCTION deletions_to_copy() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION deletions_to_copy() TO recordant_app;

-- The copy of this one is kept.
CREATE FUNCTION deletion_copied(p_company varchar(26), p_id varchar(26)) RETURNS void
    LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$ DELETE FROM deletions_due WHERE company_id = p_company AND id = p_id $$;
REVOKE ALL ON FUNCTION deletion_copied(varchar, varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION deletion_copied(varchar, varchar) TO recordant_app;

-- Whether one has waited for its copy since before `p_since`.
CREATE FUNCTION deletion_waits(p_since timestamptz) RETURNS boolean
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$ SELECT EXISTS (SELECT 1 FROM deletions_due WHERE deleted_at < p_since) $$;
REVOKE ALL ON FUNCTION deletion_waits(timestamptz) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION deletion_waits(timestamptz) TO recordant_app;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_copy;

ALTER TABLE alerts DROP CONSTRAINT alerts_kind_check;
ALTER TABLE alerts ADD CONSTRAINT alerts_kind_check
    CHECK (kind IN ('files_wait', 'scanner_silent', 'signatures_old', 'file_changed', 'checks_late',
                    'log_changed', 'log_unchecked', 'security_log_waits', 'deletion_waits'));
