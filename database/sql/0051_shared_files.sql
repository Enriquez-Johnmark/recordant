-- The same file twice in a company is stored once (W3.8, D-070, D-194).
--
-- squawk-ignore-file require-concurrent-index-creation, adding-foreign-key-constraint, constraint-missing-not-valid
-- An index built the usual way holds up writes while it is built. There is
-- no live service yet (CT-08); from then on, build one `online`.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- 1. A file is found by what is in it, inside one company only.
CREATE INDEX original_files_by_content ON original_files (company_id, sha256);

-- 2. The files a Document uses or used that were stored for another one.
--    What is stored for a Document is named after it, so erasing it finds
--    every copy (D-188); one it shared is found by its row here, also when
--    the Version that used it was deleted before.
CREATE TABLE shared_files (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    document_id varchar(26) NOT NULL,
    storage_key text NOT NULL CHECK (storage_key <> ''),
    PRIMARY KEY (company_id, document_id, storage_key),
    CONSTRAINT shared_files_of_a_document
        FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id) ON DELETE CASCADE
);

ALTER TABLE shared_files ENABLE ROW LEVEL SECURITY;
ALTER TABLE shared_files FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON shared_files TO recordant_app, recordant_purge, recordant_worker
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

-- Written as a Version is, whoever adds it, and never changed.
GRANT SELECT, INSERT ON shared_files TO recordant_app;
GRANT INSERT ON shared_files TO recordant_worker;
GRANT SELECT ON shared_files TO recordant_purge;

CREATE FUNCTION remember_a_shared_file() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
BEGIN
    INSERT INTO shared_files (company_id, document_id, storage_key)
    SELECT NEW.company_id, NEW.document_id, o.storage_key
    FROM original_files o
    WHERE o.company_id = NEW.company_id AND o.version_id = NEW.id
      AND EXISTS (SELECT 1 FROM original_files other
                  JOIN versions v ON v.company_id = other.company_id AND v.id = other.version_id
                  WHERE other.company_id = o.company_id AND other.sha256 = o.sha256
                    AND other.storage_key = o.storage_key AND v.document_id <> NEW.document_id)
    ON CONFLICT DO NOTHING;
    RETURN NULL;
END
$$;
REVOKE ALL ON FUNCTION remember_a_shared_file() FROM PUBLIC;
CREATE TRIGGER versions_remember_a_shared_file
    AFTER INSERT ON versions
    FOR EACH ROW EXECUTE FUNCTION remember_a_shared_file();

-- 3. A permanent delete gives those files too (as in 0036, with the last
--    line of the list). Each is removed only when no Version uses it.
GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;

CREATE OR REPLACE FUNCTION purge_trashed_document(p_document varchar(26), p_erase boolean)
    RETURNS TABLE (storage_key text)
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
DECLARE
    v_company varchar(26) := app_company_id();
    v_versions varchar(26)[];
    v_keys text[];
BEGIN
    IF NOT EXISTS (SELECT 1 FROM documents d
                   WHERE d.company_id = v_company AND d.id = p_document AND d.trashed_at IS NOT NULL) THEN
        RAISE EXCEPTION 'only what is in Trash can be deleted permanently'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    v_versions := ARRAY(SELECT v.id FROM versions v WHERE v.company_id = v_company AND v.document_id = p_document);
    v_keys := ARRAY(
        SELECT o.storage_key FROM original_files o WHERE o.company_id = v_company AND o.version_id = ANY (v_versions)
        UNION
        SELECT f.storage_key FROM derived_files f WHERE f.company_id = v_company AND f.version_id = ANY (v_versions)
        UNION
        SELECT s.storage_key FROM shared_files s WHERE s.company_id = v_company AND s.document_id = p_document);
    IF p_erase THEN
        PERFORM blank_payloads(ARRAY(
            SELECT l.id FROM activity_log l
            WHERE l.company_id = v_company
              AND ((l.subject_type = 'document' AND l.subject_id = p_document)
                   OR (l.subject_type = 'version'
                       AND (l.subject_id = ANY (v_versions)
                            OR l.subject_id IN (
                                SELECT gone.subject_id FROM activity_log gone
                                JOIN activity_payloads gp ON gp.company_id = gone.company_id AND gp.entry_id = gone.id
                                WHERE gone.company_id = v_company AND gone.action = 'version.permanently_deleted'
                                  AND gp.payload ->> 'document_id' = p_document))))));
    END IF;
    DELETE FROM derived_files f WHERE f.company_id = v_company AND f.version_id = ANY (v_versions);
    DELETE FROM original_files o WHERE o.company_id = v_company AND o.version_id = ANY (v_versions);
    DELETE FROM version_states s WHERE s.company_id = v_company AND s.version_id = ANY (v_versions);
    DELETE FROM versions v WHERE v.company_id = v_company AND v.id = ANY (v_versions);
    DELETE FROM uploads u
    WHERE u.company_id = v_company AND (u.document_id = p_document OR u.for_document_id = p_document);
    DELETE FROM documents d WHERE d.company_id = v_company AND d.id = p_document AND d.trashed_at IS NOT NULL;
    -- Restored meanwhile: everything above rolls back with this.
    IF NOT FOUND THEN
        RAISE EXCEPTION 'only what is in Trash can be deleted permanently'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN QUERY SELECT unnest(v_keys);
END
$$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
