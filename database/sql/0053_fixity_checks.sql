-- Whether each stored file is still what was stored (W5.3, D-061, D-196).
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

-- 1. What each check of a Version's Original file found, for good. The
--    worker alone adds one, and nobody changes one. It goes with the file's
--    own row at a permanent delete.
CREATE TABLE fixity_checks (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    version_id varchar(26) NOT NULL,
    checked_at timestamptz NOT NULL,
    outcome text NOT NULL CHECK (outcome IN ('sound', 'changed', 'missing')),
    PRIMARY KEY (company_id, version_id, checked_at),
    CONSTRAINT fixity_checks_of_a_file
        FOREIGN KEY (company_id, version_id) REFERENCES original_files (company_id, version_id) ON DELETE CASCADE
);
CREATE INDEX fixity_checks_that_failed ON fixity_checks (company_id, version_id) WHERE outcome <> 'sound';

ALTER TABLE fixity_checks ENABLE ROW LEVEL SECURITY;
ALTER TABLE fixity_checks FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON fixity_checks TO recordant_app, recordant_worker
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT ON fixity_checks TO recordant_app;
GRANT SELECT, INSERT ON fixity_checks TO recordant_worker;

-- 2. Whether the file of a Version may be used: the last check found it as
--    it was stored, or none was made yet.
CREATE FUNCTION file_is_sound(p_company varchar(26), p_version varchar(26)) RETURNS boolean
    LANGUAGE sql STABLE SET search_path = public
    AS $$
    SELECT coalesce((SELECT f.outcome = 'sound' FROM fixity_checks f
                     WHERE f.company_id = p_company AND f.version_id = p_version
                     ORDER BY f.checked_at DESC LIMIT 1), true)
$$;
REVOKE ALL ON FUNCTION file_is_sound(varchar, varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION file_is_sound(varchar, varchar) TO recordant_app, recordant_worker;

-- 3. The company's admins were told that a file does not match: here from
--    then until it is over, so that they hear of it once.
CREATE TABLE fixity_notices (
    company_id varchar(26) PRIMARY KEY REFERENCES companies (id),
    since timestamptz NOT NULL
);

ALTER TABLE fixity_notices ENABLE ROW LEVEL SECURITY;
ALTER TABLE fixity_notices FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON fixity_notices TO recordant_app
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT, INSERT, DELETE ON fixity_notices TO recordant_app;

-- 4. What we are told of too (W3.3 made the table).
ALTER TABLE alerts DROP CONSTRAINT alerts_kind_check;
ALTER TABLE alerts ADD CONSTRAINT alerts_kind_check
    CHECK (kind IN ('files_wait', 'scanner_silent', 'signatures_old', 'file_changed', 'checks_late'));
