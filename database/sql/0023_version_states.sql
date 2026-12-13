-- Version states, Official marking and Drafts (W2.2, D-150, D-036, D-037,
-- D-038). A Version never changes (D-149), so its state lives beside it:
-- one row per Version in version_states, holding its current state and,
-- when withdrawn, the reason. The history of states is the Activity log.
--
-- A Version starts as a Draft. Marking one Official makes the Document's
-- current Official Superseded; Withdrawing the Official needs a reason and
-- leaves the Document with none; a Superseded or Withdrawn Version can be
-- marked Official again (a restore). The database refuses every other move,
-- whatever the code does.

-- 1. A Version's state names its Document too, so the database can keep one
--    Official per Document; the reference includes both, so the two always
--    agree.
ALTER TABLE versions
    ADD CONSTRAINT versions_id_with_document UNIQUE (company_id, id, document_id);

CREATE TABLE version_states (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    version_id varchar(26) NOT NULL,
    document_id varchar(26) NOT NULL,
    state text NOT NULL DEFAULT 'draft'
        CHECK (state IN ('draft', 'official', 'superseded', 'withdrawn')),
    reason text CHECK (reason IS NULL OR (btrim(reason) <> '' AND char_length(reason) <= 1000)),
    changed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, version_id),
    CONSTRAINT version_states_withdrawn_with_a_reason CHECK ((state = 'withdrawn') = (reason IS NOT NULL)),
    FOREIGN KEY (company_id, version_id, document_id)
        REFERENCES versions (company_id, id, document_id) ON DELETE CASCADE
);
-- At most one Official Version per Document, and none is allowed.
CREATE UNIQUE INDEX version_states_one_official
    ON version_states (company_id, document_id) WHERE state = 'official';
CREATE INDEX version_states_document_index ON version_states (company_id, document_id);

-- 2. The choice made at filing (D-036) moves here. A filed Document marked
--    Official has its latest Version Official and any earlier ones
--    Superseded; every other Version is a Draft. Forced row-level security
--    hides company rows from the schema owner who runs migrations, so lift
--    the forcing for this transaction only and put it back below (as 0022
--    did).
ALTER TABLE documents NO FORCE ROW LEVEL SECURITY;
ALTER TABLE versions NO FORCE ROW LEVEL SECURITY;

INSERT INTO version_states (company_id, version_id, document_id, state)
SELECT v.company_id, v.id, v.document_id,
       CASE
           WHEN d.status = 'inbox' OR d.file_as <> 'official' THEN 'draft'
           WHEN v.number = max(v.number) OVER (PARTITION BY v.company_id, v.document_id) THEN 'official'
           ELSE 'superseded'
       END
FROM versions v
JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id;

ALTER TABLE documents FORCE ROW LEVEL SECURITY;
ALTER TABLE versions FORCE ROW LEVEL SECURITY;

ALTER TABLE documents DROP COLUMN file_as;

-- 3. Every new Version gets its state row, as a Draft.
CREATE FUNCTION start_as_draft() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    INSERT INTO version_states (company_id, version_id, document_id)
    VALUES (NEW.company_id, NEW.id, NEW.document_id);
    RETURN NULL;
END
$$;

CREATE TRIGGER versions_start_as_drafts
    AFTER INSERT ON versions
    FOR EACH ROW EXECUTE FUNCTION start_as_draft();

-- A state row is only ever written as a Draft; it moves from there.
CREATE FUNCTION check_new_version_state() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.state <> 'draft' OR NEW.reason IS NOT NULL THEN
        RAISE EXCEPTION 'a Version starts as a Draft' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER version_states_start_as_drafts
    BEFORE INSERT ON version_states
    FOR EACH ROW EXECUTE FUNCTION check_new_version_state();

-- 4. The moves. Marking a Version Official supersedes the Document's
--    current Official first, in the same statement; markings on one
--    Document take turns, so two at once leave exactly one Official, the
--    later. Only that supersedes a Version: an Official is never set
--    Superseded on its own, which would leave the Document with none and no
--    reason given.
CREATE FUNCTION move_the_version_state() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.company_id <> OLD.company_id OR NEW.version_id <> OLD.version_id
       OR NEW.document_id <> OLD.document_id THEN
        RAISE EXCEPTION 'a Version''s state stays with its Version'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NEW.state = OLD.state THEN
        RAISE EXCEPTION 'the Version is already %', OLD.state
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    CASE NEW.state
        WHEN 'official' THEN
            IF NOT EXISTS (SELECT 1 FROM documents d
                           WHERE d.company_id = NEW.company_id AND d.id = NEW.document_id
                             AND d.status <> 'inbox') THEN
                RAISE EXCEPTION 'a Version of an Inbox item stays a Draft'
                    USING ERRCODE = 'integrity_constraint_violation';
            END IF;
            PERFORM pg_advisory_xact_lock(
                hashtextextended('recordant.versions:' || NEW.company_id || ':' || NEW.document_id, 0));
            UPDATE version_states s
            SET state = 'superseded', changed_at = now()
            WHERE s.company_id = NEW.company_id AND s.document_id = NEW.document_id
              AND s.state = 'official' AND s.version_id <> NEW.version_id;
        WHEN 'superseded' THEN
            IF OLD.state <> 'official' OR pg_trigger_depth() < 2 THEN
                RAISE EXCEPTION 'only marking another Version Official supersedes one'
                    USING ERRCODE = 'integrity_constraint_violation';
            END IF;
        WHEN 'withdrawn' THEN
            IF OLD.state <> 'official' THEN
                RAISE EXCEPTION 'only the Official Version can be withdrawn'
                    USING ERRCODE = 'integrity_constraint_violation';
            END IF;
        ELSE
            RAISE EXCEPTION 'a Version never goes back to Draft'
                USING ERRCODE = 'integrity_constraint_violation';
    END CASE;
    NEW.changed_at := now();
    RETURN NEW;
END
$$;

CREATE TRIGGER version_states_move
    BEFORE UPDATE ON version_states
    FOR EACH ROW EXECUTE FUNCTION move_the_version_state();

CREATE TRIGGER version_states_no_truncate
    BEFORE TRUNCATE ON version_states
    FOR EACH STATEMENT EXECUTE FUNCTION block_changes();

-- 5. A later Version records the number of the Document's Official when it
--    was added (or none), so "based on vN" never changes. The database
--    gives it, as it gives the number.
ALTER TABLE versions
    ADD COLUMN based_on integer,
    ADD CONSTRAINT versions_based_on_an_earlier_version CHECK (based_on > 0 AND based_on < number);

CREATE FUNCTION record_what_the_version_is_based_on() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.based_on IS NOT NULL THEN
        RAISE EXCEPTION 'what a Version is based on comes from its Document'
            USING ERRCODE = 'insufficient_privilege';
    END IF;
    SELECT v.number INTO NEW.based_on
    FROM version_states s
    JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
    WHERE s.company_id = NEW.company_id AND s.document_id = NEW.document_id AND s.state = 'official';
    RETURN NEW;
END
$$;

-- After versions_are_numbered (triggers fire in name order), which locks
-- the Document's row.
CREATE TRIGGER versions_record_what_they_are_based_on
    BEFORE INSERT ON versions
    FOR EACH ROW EXECUTE FUNCTION record_what_the_version_is_based_on();

-- Trigger functions run as triggers only; nobody needs to call them.
REVOKE ALL ON FUNCTION start_as_draft(), check_new_version_state(), move_the_version_state(),
    record_what_the_version_is_based_on()
    FROM PUBLIC;

-- 6. Each company sees only its own rows. The app reads states, adds them
--    through new Versions and moves them; it never deletes one. The purge
--    role removes them with their Versions (D-101).
ALTER TABLE version_states ENABLE ROW LEVEL SECURITY;
ALTER TABLE version_states FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON version_states TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT, INSERT ON version_states TO recordant_app;
GRANT UPDATE (state, reason, changed_at) ON version_states TO recordant_app;
GRANT SELECT, DELETE ON version_states TO recordant_purge;
