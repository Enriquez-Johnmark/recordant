-- How each file arrived (W3.7, D-247), and taking something out of the Inbox
-- for good.
--
-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint
-- What is added here is empty in every row, and no client uses the app yet.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. Who sent a file and when is there already. How: from a person's browser,
--    made from a template, in an import, or by a company's own software. And
--    from what: the browser and its system, or the name of the connection.
--    An upload carries both until its file is a Version, which keeps them for
--    good. Files sent before this have neither.
ALTER TABLE uploads
    ADD COLUMN channel text CHECK (channel IN ('person', 'template', 'import', 'connection')),
    ADD COLUMN sent_from text CHECK (length(sent_from) BETWEEN 1 AND 200),
    ADD CONSTRAINT uploads_arrived_from_somewhere CHECK (num_nonnulls(channel, sent_from) IN (0, 2));
ALTER TABLE versions
    ADD COLUMN channel text CHECK (channel IN ('person', 'template', 'import', 'connection')),
    ADD COLUMN sent_from text CHECK (length(sent_from) BETWEEN 1 AND 200),
    ADD CONSTRAINT versions_arrived_from_somewhere CHECK (num_nonnulls(channel, sent_from) IN (0, 2));

-- 2. Someone may take an item out of the Inbox because it is not needed.
ALTER TABLE documents
    DROP CONSTRAINT documents_put_aside_for_check,
    ADD CONSTRAINT documents_put_aside_for_check CHECK (put_aside_for IN ('same_file', 'not_needed'));

-- 3. What was out of the Inbox for 30 days is deleted for good, as what is in
--    Trash is. The period is here, so that nothing goes sooner.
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
                   WHERE d.company_id = v_company AND d.id = p_document AND (d.trashed_at IS NOT NULL OR d.put_aside_at < now() - interval '30 days')) THEN
        RAISE EXCEPTION 'only what is in Trash, or was out of the Inbox for 30 days, can be deleted permanently'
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
                   OR (l.subject_type = 'version' AND l.subject_id = ANY (v_versions))
                   -- A Version of it that was deleted before: its entries are
                   -- the Document's in the chain, whatever became of the one
                   -- that says so.
                   OR l.id IN (SELECT c.entry_id FROM activity_chain c
                               WHERE c.company_id = v_company AND c.document_id = p_document)
                   OR (l.subject_type = 'version'
                       AND l.subject_id IN (
                           SELECT gone.subject_id FROM activity_log gone
                           JOIN activity_payloads gp ON gp.company_id = gone.company_id AND gp.entry_id = gone.id
                           WHERE gone.company_id = v_company AND gone.action = 'version.permanently_deleted'
                             AND gp.payload ->> 'document_id' = p_document)))));
    END IF;
    DELETE FROM derived_files f WHERE f.company_id = v_company AND f.version_id = ANY (v_versions);
    DELETE FROM original_files o WHERE o.company_id = v_company AND o.version_id = ANY (v_versions);
    DELETE FROM version_states s WHERE s.company_id = v_company AND s.version_id = ANY (v_versions);
    DELETE FROM versions v WHERE v.company_id = v_company AND v.id = ANY (v_versions);
    DELETE FROM uploads u
    WHERE u.company_id = v_company AND (u.document_id = p_document OR u.for_document_id = p_document);
    DELETE FROM documents d WHERE d.company_id = v_company AND d.id = p_document AND (d.trashed_at IS NOT NULL OR d.put_aside_at < now() - interval '30 days');
    -- Restored meanwhile: everything above rolls back with this.
    IF NOT FOUND THEN
        RAISE EXCEPTION 'only what is in Trash, or was out of the Inbox for 30 days, can be deleted permanently'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN QUERY SELECT unnest(v_keys);
END
$$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
