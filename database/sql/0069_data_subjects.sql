-- Data-subject tools (W11.4, D-215): a deleted Contact is erased for good, and
-- the details of chosen Activity log entries are blanked. What stays is that
-- something happened, when and by whom, so the hash chain keeps verifying.

-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint, require-concurrent-index-creation, adding-field-with-default
-- The checks on deletions_due and activity_log make room for more kinds and are
-- otherwise the same. Each has to hold for every row from the start, and no
-- company works on the app yet, so the index and the columns of words, which
-- rewrite their tables, keep nobody waiting.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- 1. The ledger outside the database has these too, so that a restore from
--    backup erases them again (W7.4, D-199). Its table is small: an entry
--    waits here a minute.
ALTER TABLE deletions_due DROP CONSTRAINT deletions_due_kind_check;
ALTER TABLE deletions_due ADD CONSTRAINT deletions_due_kind_check
    CHECK (kind IN ('document', 'version', 'company', 'contact', 'entry'));

-- 2. An erased Contact keeps its place, so that Links and Projects that had it
--    still say there was one, and holds nothing of who it was.
ALTER TABLE contacts ADD COLUMN erased_at timestamptz;
ALTER TABLE contacts ADD CONSTRAINT contacts_erased_holds_nothing CHECK (
    erased_at IS NULL
    OR (deleted_at IS NOT NULL AND name = 'Erased Contact' AND NOT client AND NOT supplier
        AND num_nonnulls(tin, address, email, phone) = 0));
GRANT UPDATE (name, client, supplier, tin, address, email, phone, revision, updated_at, erased_at)
    ON contacts TO recordant_purge;

-- 3. A report on one person that is taken away records where from, as the
--    export of the log and of the company do (0067). It is about the company.
ALTER TABLE activity_log
    DROP CONSTRAINT activity_log_only_access_records_where_from,
    ADD CONSTRAINT activity_log_only_access_records_where_from CHECK (
        CASE WHEN action IN ('activity.exported', 'company.export_downloaded', 'personal_data.exported')
            THEN version IS NULL AND bucket IS NULL AND ip IS NOT NULL AND device IS NOT NULL
                AND actor_id IS NOT NULL AND subject_id IS NULL
                AND subject_type IS NOT DISTINCT FROM
                    CASE action WHEN 'activity.exported' THEN 'activity_log' ELSE 'company' END
            ELSE (version IS NULL AND ip IS NULL AND device IS NULL AND bucket IS NULL)
                OR (version IS NOT NULL AND ip IS NOT NULL AND device IS NOT NULL
                    AND actor_id IS NOT NULL AND subject_type = 'document' AND subject_id IS NOT NULL)
        END
    );

GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;

-- 4. Erasing.

-- Whether the ledger has each of `p_items` as one of `p_kind`.
CREATE FUNCTION erasure_is_kept(p_kind text, p_items varchar(26)[]) RETURNS void
    LANGUAGE plpgsql STABLE SET search_path = public
    AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM unnest(p_items) AS item (id)
               WHERE NOT EXISTS (SELECT 1 FROM deletions_due d
                                 WHERE d.company_id = app_company_id() AND d.kind = p_kind
                                   AND d.item_id = item.id AND d.category = 'erasure')) THEN
        RAISE EXCEPTION 'an erasure is kept outside the database too'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
END
$$;

-- Erase a deleted Contact of the current company, with its people and what
-- the Activity log says of it.
CREATE FUNCTION erase_contact(p_contact varchar(26)) RETURNS void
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
    PERFORM blank_payloads(ARRAY(
        SELECT l.id FROM activity_log l
        WHERE l.company_id = app_company_id() AND l.subject_type = 'contact' AND l.subject_id = p_contact));
END
$$;

-- Whether the details of such an entry may be blanked on their own: where
-- people typed names. Never where they say who was given what rights, who
-- took records away, or what we did ourselves.
CREATE FUNCTION details_can_be_erased(p_action text) RETURNS boolean
    LANGUAGE sql IMMUTABLE SET search_path = public
    AS $$
    SELECT split_part(p_action, '.', 1) IN ('document', 'version', 'contact', 'project', 'document_type',
                                            'link_type', 'filter', 'invitation', 'upload')
        OR p_action IN ('folder.created', 'folder.renamed', 'folder.deleted')
$$;

-- Blank the details of these entries of the current company.
CREATE FUNCTION erase_details(p_entries varchar(26)[]) RETURNS void
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    PERFORM erasure_is_kept('entry', p_entries);
    IF EXISTS (SELECT 1 FROM activity_log l
               WHERE l.company_id = app_company_id() AND l.id = ANY (p_entries)
                 AND NOT details_can_be_erased(l.action)) THEN
        RAISE EXCEPTION 'the details of such an entry stay'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    PERFORM blank_payloads(p_entries);
END
$$;

-- 5. Erasing a Document finds the entries of its deleted Versions by the
--    chain, now that the entry that named them may have been blanked. The
--    rest is as it was (0051).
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
    DELETE FROM documents d WHERE d.company_id = v_company AND d.id = p_document AND d.trashed_at IS NOT NULL;
    -- Restored meanwhile: everything above rolls back with this.
    IF NOT FOUND THEN
        RAISE EXCEPTION 'only what is in Trash can be deleted permanently'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN QUERY SELECT unnest(v_keys);
END
$$;

REVOKE ALL ON FUNCTION erasure_is_kept(text, varchar[]), erase_contact(varchar), details_can_be_erased(text),
    erase_details(varchar[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION erase_contact(varchar), details_can_be_erased(text), erase_details(varchar[])
    TO recordant_app;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;

-- 5. A report on one person looks for their name everywhere. Taking every
--    Contact, Project and entry of a large company apart for it took longer
--    than a request may, so their words are kept, as a Document's are (0060).
--    Whoever writes or blanks one makes its words too.
GRANT EXECUTE ON FUNCTION plain_words(text), joined_numbers(text), bare_numbers(text), words_of(text), values_in(jsonb)
    TO recordant_console, recordant_purge, recordant_search;
ALTER TABLE contacts ADD COLUMN words tsvector NOT NULL GENERATED ALWAYS AS (
    words_of(name || ' ' || coalesce(tin, '') || ' ' || coalesce(address, '') || ' ' || coalesce(email, '')
             || ' ' || coalesce(phone, ''))) STORED;
ALTER TABLE contact_people ADD COLUMN words tsvector NOT NULL GENERATED ALWAYS AS (
    words_of(name || ' ' || coalesce(job, '') || ' ' || coalesce(email, '') || ' ' || coalesce(phone, ''))) STORED;
ALTER TABLE projects ADD COLUMN words tsvector NOT NULL GENERATED ALWAYS AS (
    words_of(name || ' ' || coalesce(code, ''))) STORED;
-- An entry's words are in an index alone: nothing is added to what the hash
-- chain vouches for, and blanked details leave nothing behind.
CREATE INDEX activity_payloads_words ON activity_payloads USING gin (company_id, words_of(values_in(payload)));
CREATE POLICY searched ON activity_payloads FOR SELECT TO recordant_search USING (true);
GRANT SELECT (company_id, entry_id, payload) ON activity_payloads TO recordant_search;

GRANT CREATE ON SCHEMA public TO recordant_search;
SET LOCAL ROLE recordant_search;

-- The entries of the current company whose details have any of `p_words`. Like
-- the others that look words up (0060), it asks nobody what they may open:
-- the Activity log's reader does.
CREATE FUNCTION entries_with(p_words tsquery[]) RETURNS TABLE (entry_id varchar(26))
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT DISTINCT p.entry_id
    FROM unnest(p_words) AS w (word)
    JOIN activity_payloads p ON p.company_id = app_company_id() AND words_of(values_in(p.payload)) @@ w.word
$$;

-- What versions_with (0060) says, for these Versions alone: what is in Trash
-- is little, and need not wait for every page of the company.
CREATE FUNCTION versions_among(p_versions varchar(26)[], p_words tsquery[])
    RETURNS TABLE (version_id varchar(26), mask integer)
    LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public
    AS $$
    SELECT p.version_id, bit_or(1 << (w.place::integer - 1))
    FROM unnest(p_versions) AS v (id)
    JOIN page_texts p ON p.company_id = app_company_id() AND p.version_id = v.id
    JOIN unnest(p_words) WITH ORDINALITY AS w (word, place) ON p.words @@ w.word
    GROUP BY p.version_id
$$;
REVOKE ALL ON FUNCTION entries_with(tsquery[]), versions_among(varchar[], tsquery[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION entries_with(tsquery[]), versions_among(varchar[], tsquery[]) TO recordant_app;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_search;
