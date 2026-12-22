-- A new Version of a filed Document (W2.13, D-158). The upload names the
-- Document it is for while it is sent and checked; once the file is a
-- Version, document_id says so as for any upload.
ALTER TABLE uploads
    ADD COLUMN for_document_id varchar(26),
    ADD CONSTRAINT uploads_for_a_document_of_the_company
        FOREIGN KEY (company_id, for_document_id) REFERENCES documents (company_id, id),
    ADD CONSTRAINT uploads_go_to_the_document_they_are_for
        CHECK (for_document_id IS NULL OR document_id IS NULL OR document_id = for_document_id);
CREATE INDEX uploads_for_document ON uploads (company_id, for_document_id) WHERE for_document_id IS NOT NULL;

-- Permanent delete (W2.10, D-155) removes these uploads too: also one still
-- being checked, whose file then becomes nothing, and one refused. The rest
-- of the function is as in 0030.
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
        SELECT f.storage_key FROM derived_files f WHERE f.company_id = v_company AND f.version_id = ANY (v_versions));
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
