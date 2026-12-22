-- Trash and permanent delete (W2.10, D-155, D-041, D-082, D-098, D-101).
--
-- A filed Document, or one of its Versions, can be moved to Trash and
-- restored. Trash is a mark, who and when: the row stays where it is, with
-- everything else about it untouched, and nothing leaves Trash on its own.
-- A Version never changes (D-149), so its mark sits with its state, in
-- version_states. Permanent delete goes through two functions that run as
-- the purge role and refuse whatever is not in Trash; the app itself gains
-- no right to delete a Document, a Version or a file record.

-- 1. The marks.
ALTER TABLE documents
    ADD COLUMN trashed_at timestamptz,
    ADD COLUMN trashed_by bigint REFERENCES users (id),
    ADD CONSTRAINT documents_trashed_by_someone CHECK ((trashed_at IS NULL) = (trashed_by IS NULL)),
    -- An Inbox item is discarded instead (W3.7).
    ADD CONSTRAINT documents_trashed_once_filed CHECK (trashed_at IS NULL OR status <> 'inbox');
CREATE INDEX documents_trash_index ON documents (company_id, trashed_at) WHERE trashed_at IS NOT NULL;

ALTER TABLE version_states
    ADD COLUMN trashed_at timestamptz,
    ADD COLUMN trashed_by bigint REFERENCES users (id),
    ADD CONSTRAINT version_states_trashed_by_someone CHECK ((trashed_at IS NULL) = (trashed_by IS NULL)),
    -- The Official Version is withdrawn first (D-041).
    ADD CONSTRAINT version_states_official_never_in_trash CHECK (trashed_at IS NULL OR state <> 'official');
CREATE INDEX version_states_trash_index ON version_states (company_id, trashed_at) WHERE trashed_at IS NOT NULL;

GRANT UPDATE (trashed_at, trashed_by) ON version_states TO recordant_app;

-- 2. A Document in Trash stays as it was: going in and coming out change the
--    mark and nothing else, and nothing changes while it is there. Adding a
--    Version counts on the Document's row (0020), so that is refused too.
CREATE FUNCTION keep_a_trashed_document() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    marks CONSTANT text[] := ARRAY['trashed_at', 'trashed_by', 'updated_at'];
BEGIN
    IF (OLD.trashed_at IS NULL) = (NEW.trashed_at IS NULL)
       OR to_jsonb(NEW) - marks <> to_jsonb(OLD) - marks THEN
        RAISE EXCEPTION 'a Document in Trash stays as it was'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER documents_kept_in_trash
    BEFORE UPDATE ON documents
    FOR EACH ROW
    WHEN (OLD.trashed_at IS NOT NULL OR NEW.trashed_at IS NOT NULL)
    EXECUTE FUNCTION keep_a_trashed_document();

-- 3. A Version's mark. It changes apart from the state, which stays as it
--    is in Trash; the state's own rules (0023) then see only its moves.
--    Changes to one Document take turns, so two people moving its last two
--    Versions to Trash at once cannot leave it with none. A Document in
--    Trash is handled whole: none of its Versions changes until it is back.
CREATE FUNCTION keep_a_trashed_version() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.trashed_at IS DISTINCT FROM OLD.trashed_at OR NEW.trashed_by IS DISTINCT FROM OLD.trashed_by THEN
        IF NEW.company_id <> OLD.company_id OR NEW.version_id <> OLD.version_id
           OR NEW.document_id <> OLD.document_id OR NEW.state <> OLD.state
           OR NEW.reason IS DISTINCT FROM OLD.reason OR NEW.changed_at <> OLD.changed_at
           OR (OLD.trashed_at IS NULL) = (NEW.trashed_at IS NULL) THEN
            RAISE EXCEPTION 'a Version in Trash stays as it was'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
        PERFORM pg_advisory_xact_lock(
            hashtextextended('recordant.versions:' || NEW.company_id || ':' || NEW.document_id, 0));
        IF NEW.trashed_at IS NOT NULL THEN
            IF OLD.state = 'official' THEN
                RAISE EXCEPTION 'the Official Version does not go to Trash alone'
                    USING ERRCODE = 'integrity_constraint_violation';
            END IF;
            IF NOT EXISTS (SELECT 1 FROM version_states s
                           WHERE s.company_id = NEW.company_id AND s.document_id = NEW.document_id
                             AND s.version_id <> NEW.version_id AND s.trashed_at IS NULL) THEN
                RAISE EXCEPTION 'the last Version not in Trash stays'
                    USING ERRCODE = 'integrity_constraint_violation';
            END IF;
        END IF;
    ELSIF OLD.trashed_at IS NOT NULL THEN
        RAISE EXCEPTION 'a Version in Trash stays as it was'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF EXISTS (SELECT 1 FROM documents d
               WHERE d.company_id = NEW.company_id AND d.id = NEW.document_id AND d.trashed_at IS NOT NULL) THEN
        RAISE EXCEPTION 'a Document in Trash stays as it was'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;

-- Before version_states_move (triggers fire in name order), which now runs
-- only for a move of the state.
CREATE TRIGGER version_states_kept_in_trash
    BEFORE UPDATE ON version_states
    FOR EACH ROW EXECUTE FUNCTION keep_a_trashed_version();

DROP TRIGGER version_states_move ON version_states;
CREATE TRIGGER version_states_move
    BEFORE UPDATE ON version_states
    FOR EACH ROW
    WHEN (OLD.trashed_at IS NOT DISTINCT FROM NEW.trashed_at AND OLD.trashed_by IS NOT DISTINCT FROM NEW.trashed_by)
    EXECUTE FUNCTION move_the_version_state();

-- Every new Version starts outside Trash, as it starts a Draft.
CREATE OR REPLACE FUNCTION check_new_version_state() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.state <> 'draft' OR NEW.reason IS NOT NULL OR NEW.trashed_at IS NOT NULL THEN
        RAISE EXCEPTION 'a Version starts as a Draft' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;

REVOKE ALL ON FUNCTION keep_a_trashed_document(), keep_a_trashed_version() FROM PUBLIC;

-- 4. Permanent delete. The purge role (D-101) owns both functions, so what
--    they do is bound by its rights and by the company's row-level security,
--    and the write-once triggers let it through. It gains the two rights it
--    lacked. The migrating user must be able to hand them over, as for the
--    sign-in lookup (0003).
DO $$
BEGIN
    IF NOT (SELECT rolsuper FROM pg_roles WHERE rolname = current_user)
       AND NOT pg_has_role(current_user, 'recordant_purge', 'SET') THEN
        BEGIN
            EXECUTE format('GRANT recordant_purge TO %I WITH INHERIT FALSE, SET TRUE', current_user);
        EXCEPTION WHEN insufficient_privilege THEN
            RAISE EXCEPTION 'role recordant_purge was created by another user, so % cannot take it on', current_user
                USING HINT = format('A database administrator must run once: GRANT recordant_purge TO %I WITH INHERIT FALSE, SET TRUE', current_user);
        END;
    END IF;
END
$$;

GRANT SELECT, DELETE ON documents, uploads TO recordant_purge;

GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;

-- Blank the payloads of these entries (data-subject erasure, D-061): the
-- entries stay, with who, what and when.
CREATE FUNCTION blank_payloads(p_entries varchar(26)[]) RETURNS void
    LANGUAGE sql VOLATILE SET search_path = public
    AS $$
    UPDATE activity_payloads p
    SET payload = '{}'::jsonb, redacted_at = now()
    WHERE p.company_id = app_company_id() AND p.entry_id = ANY (p_entries) AND p.redacted_at IS NULL
$$;

-- Delete a trashed Document of the current company with its Versions, its
-- file records and the upload it came from. Gives the storage keys of its
-- files, for the job that removes them afterwards (row before object,
-- D-075). With p_erase, every earlier Activity log entry about the Document
-- or a Version of it, also one deleted before, loses its payload.
CREATE FUNCTION purge_trashed_document(p_document varchar(26), p_erase boolean)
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
    DELETE FROM uploads u WHERE u.company_id = v_company AND u.document_id = p_document;
    DELETE FROM documents d WHERE d.company_id = v_company AND d.id = p_document AND d.trashed_at IS NOT NULL;
    -- Restored meanwhile: everything above rolls back with this.
    IF NOT FOUND THEN
        RAISE EXCEPTION 'only what is in Trash can be deleted permanently'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN QUERY SELECT unnest(v_keys);
END
$$;

-- The same for one trashed Version of a Document that is not in Trash
-- itself. The upload it came from goes too, unless another Version of the
-- Document holds the same file. With p_erase, the entry of that upload is
-- blanked with the Version's own: it holds the file's name.
CREATE FUNCTION purge_trashed_version(p_version varchar(26), p_erase boolean)
    RETURNS TABLE (storage_key text)
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
DECLARE
    v_company varchar(26) := app_company_id();
    v_document varchar(26);
    v_sha256 text;
    v_keys text[];
BEGIN
    SELECT s.document_id, o.sha256 INTO v_document, v_sha256
    FROM version_states s
    JOIN documents d ON d.company_id = s.company_id AND d.id = s.document_id
    JOIN original_files o ON o.company_id = s.company_id AND o.version_id = s.version_id
    WHERE s.company_id = v_company AND s.version_id = p_version
      AND s.trashed_at IS NOT NULL AND d.trashed_at IS NULL;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'only what is in Trash can be deleted permanently'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    v_keys := ARRAY(
        SELECT o.storage_key FROM original_files o WHERE o.company_id = v_company AND o.version_id = p_version
        UNION
        SELECT f.storage_key FROM derived_files f WHERE f.company_id = v_company AND f.version_id = p_version);
    IF EXISTS (SELECT 1 FROM versions v
               JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
               WHERE v.company_id = v_company AND v.document_id = v_document AND v.id <> p_version
                 AND o.sha256 = v_sha256) THEN
        v_sha256 := NULL;
    END IF;
    IF p_erase THEN
        PERFORM blank_payloads(ARRAY(
            SELECT l.id FROM activity_log l
            LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
            WHERE l.company_id = v_company
              AND ((l.subject_type = 'version' AND l.subject_id = p_version)
                   OR (l.action = 'document.uploaded' AND l.subject_id = v_document
                       AND p.payload ->> 'sha256' = v_sha256))));
    END IF;
    DELETE FROM derived_files f WHERE f.company_id = v_company AND f.version_id = p_version;
    DELETE FROM original_files o WHERE o.company_id = v_company AND o.version_id = p_version;
    DELETE FROM version_states s
    WHERE s.company_id = v_company AND s.version_id = p_version AND s.trashed_at IS NOT NULL;
    -- Restored meanwhile: everything above rolls back with this.
    IF NOT FOUND THEN
        RAISE EXCEPTION 'only what is in Trash can be deleted permanently'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    DELETE FROM versions v WHERE v.company_id = v_company AND v.id = p_version;
    DELETE FROM uploads u
    WHERE u.company_id = v_company AND u.document_id = v_document AND u.sha256 = v_sha256;
    RETURN QUERY SELECT unnest(v_keys);
END
$$;

REVOKE ALL ON FUNCTION blank_payloads(varchar[]), purge_trashed_document(varchar, boolean),
    purge_trashed_version(varchar, boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION purge_trashed_document(varchar, boolean), purge_trashed_version(varchar, boolean)
    TO recordant_app;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
