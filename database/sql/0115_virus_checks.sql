-- Stored files are shown to the virus scanner again (W16.8, D-257): a virus
-- may become known after its file arrived.
--
-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint
-- `alerts` has a handful of rows, in a table that only this list limits.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. What the scanner said of a Version's file when it last looked at it
--    again. No row before the first time. The worker alone writes it; the web
--    server only notes that the admins were told. It goes with the file's own
--    row at a permanent delete, and with a company that left.
CREATE TABLE virus_checks (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    version_id varchar(26) NOT NULL,
    checked_at timestamptz NOT NULL,
    -- As the scanner calls it; none when it found nothing.
    virus text CHECK (length(virus) BETWEEN 1 AND 200),
    found_at timestamptz,
    told_at timestamptz,
    PRIMARY KEY (company_id, version_id),
    CONSTRAINT virus_checks_of_a_file
        FOREIGN KEY (company_id, version_id) REFERENCES original_files (company_id, version_id) ON DELETE CASCADE,
    CONSTRAINT virus_checks_say_since_when CHECK ((virus IS NULL) = (found_at IS NULL)),
    CONSTRAINT virus_checks_told_of_a_virus CHECK (told_at IS NULL OR virus IS NOT NULL)
);
CREATE INDEX virus_checks_that_found ON virus_checks (company_id, version_id) WHERE virus IS NOT NULL;

ALTER TABLE virus_checks ENABLE ROW LEVEL SECURITY;
ALTER TABLE virus_checks FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON virus_checks TO recordant_app, recordant_worker, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());

GRANT SELECT, UPDATE (told_at) ON virus_checks TO recordant_app;
GRANT SELECT, INSERT, UPDATE (checked_at, virus, found_at, told_at) ON virus_checks TO recordant_worker;
GRANT SELECT ON virus_checks TO recordant_purge;

-- 2. The virus in the file of a Version, found while it was stored or when it
--    was unlocked (W14.7): then nobody is given it.
CREATE FUNCTION virus_in_file(p_company varchar(26), p_version varchar(26)) RETURNS text
    LANGUAGE sql STABLE SET search_path = public
    AS $$
    SELECT coalesce((SELECT c.virus FROM virus_checks c
                     WHERE c.company_id = p_company AND c.version_id = p_version),
                    (SELECT u.virus FROM unlockings u
                     WHERE u.company_id = p_company AND u.version_id = p_version))
$$;
REVOKE ALL ON FUNCTION virus_in_file(varchar, varchar) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION virus_in_file(varchar, varchar) TO recordant_app, recordant_worker;

-- 3. Nothing more is made of such a file. What was made of it before stays.
CREATE OR REPLACE VIEW readable_files WITH (security_invoker = true, security_barrier = true) AS
    SELECT o.company_id, o.version_id,
           coalesce(d.storage_key, o.storage_key) AS storage_key,
           coalesce(d.sha256, o.sha256) AS sha256,
           coalesce(d.media_type, o.media_type) AS media_type,
           d.id IS NOT NULL AS unlocked
    FROM original_files o
    LEFT JOIN derived_files d
        ON d.company_id = o.company_id AND d.version_id = o.version_id AND d.kind = 'unlocked'
    WHERE (o.unchecked IS NULL OR (o.unchecked = 'password' AND d.id IS NOT NULL))
      AND NOT EXISTS (SELECT FROM virus_checks c
                      WHERE c.company_id = o.company_id AND c.version_id = o.version_id AND c.virus IS NOT NULL);

-- 4. What we are told of too.
ALTER TABLE alerts DROP CONSTRAINT alerts_kind_check;
ALTER TABLE alerts ADD CONSTRAINT alerts_kind_check
    CHECK (kind IN ('files_wait', 'scanner_silent', 'signatures_old', 'file_changed', 'checks_late',
                    'log_changed', 'log_unchecked', 'log_not_stamped', 'security_log_waits', 'deletion_waits',
                    'company_overdue', 'mail_waits', 'queue_waits', 'job_failed', 'disk_full', 'clock_off',
                    'emergency_access', 'restore_failed', 'restore_late', 'virus_stored'));
