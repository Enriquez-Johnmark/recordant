-- Every file is checked before anyone sees it, and every failure ends safely
-- (W3.3, D-047, D-048, D-193).
--
-- squawk-ignore-file constraint-missing-not-valid, adding-foreign-key-constraint, ban-drop-constraint
-- These read a table once while they are added. No client uses the app yet.
-- The one that goes is put back in the same statement, with one more state.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- 1. What the checks found of an upload.
ALTER TABLE uploads
    DROP CONSTRAINT uploads_status_check,
    -- `held` waits for an admin of the company, who accepts the risk or not.
    ADD CONSTRAINT uploads_status_check
        CHECK (status IN ('uploading', 'quarantined', 'held', 'clean', 'rejected')),
    -- The virus found, as the scanner calls it.
    ADD COLUMN virus text,
    -- Why it is or was held: it opens only with a password, or the scanner
    -- could not look into all of it.
    ADD COLUMN held_for text CHECK (held_for IN ('password', 'unfinished')),
    -- The admin who accepted the risk, and when our staff let a file through
    -- that the scanner takes for a virus. Each is for the one content whose
    -- hash is in sha256.
    ADD COLUMN accepted_by bigint REFERENCES users (id),
    ADD COLUMN released_at timestamptz,
    -- When the people who must hear of a virus were told.
    ADD COLUMN told_at timestamptz,
    -- When its file was removed from quarantine.
    ADD COLUMN cleared_at timestamptz,
    ADD CONSTRAINT uploads_are_held_for_a_reason
        CHECK (status <> 'held' OR (held_for IS NOT NULL AND sha256 IS NOT NULL)),
    ADD CONSTRAINT uploads_with_a_virus_are_refused
        CHECK (virus IS NULL OR released_at IS NOT NULL OR status = 'rejected'),
    ADD CONSTRAINT uploads_let_through_by_what_is_in_them
        CHECK (sha256 IS NOT NULL OR (accepted_by IS NULL AND released_at IS NULL));

-- 2. What stays known of a file that was let in without a whole check: its
--    Version says so wherever it shows. Original files never change (0020),
--    so neither does this.
ALTER TABLE original_files
    ADD COLUMN unchecked text CHECK (unchecked IN ('password', 'unfinished'));

-- Nothing is made from one: no preview and no text (D-048).
CREATE FUNCTION nothing_from_an_unchecked_file() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public
    AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM original_files o
               WHERE o.company_id = NEW.company_id AND o.version_id = NEW.version_id
                 AND o.unchecked IS NOT NULL) THEN
        RAISE EXCEPTION 'nothing is made from a file that was not checked completely'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION nothing_from_an_unchecked_file() FROM PUBLIC;
CREATE TRIGGER derived_files_leave_unchecked_files_alone
    BEFORE INSERT ON derived_files
    FOR EACH ROW EXECUTE FUNCTION nothing_from_an_unchecked_file();

-- 3. What the processing server last heard from the virus scanner. One row,
--    about our servers and no company. It starts as if all were well, so a
--    server that never comes up is noticed like one that stops.
CREATE TABLE scanner_reports (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    asked_at timestamptz NOT NULL DEFAULT now(),
    answered_at timestamptz NOT NULL DEFAULT now(),
    signatures_made_at timestamptz NOT NULL DEFAULT now()
);
INSERT INTO scanner_reports DEFAULT VALUES;
GRANT SELECT ON scanner_reports TO recordant_app;
GRANT SELECT, UPDATE (asked_at, answered_at, signatures_made_at) ON scanner_reports TO recordant_worker;

-- 4. What is wrong right now, so that we are told once when it starts and
--    once when it is over. No company and no file is named here.
CREATE TABLE alerts (
    kind text PRIMARY KEY CHECK (kind IN ('files_wait', 'scanner_silent', 'signatures_old')),
    since timestamptz NOT NULL DEFAULT now()
);
GRANT SELECT, INSERT, DELETE ON alerts TO recordant_app;

-- 5. What the processing server's jobs write of it (0048). It deletes the
--    row of an upload nobody finished.
GRANT UPDATE (virus, held_for, accepted_by, released_at, cleared_at) ON uploads TO recordant_worker;
GRANT DELETE ON uploads TO recordant_worker;
