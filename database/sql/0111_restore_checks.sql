-- What the checks of restored copies found (W7.5, D-255): every month AWS
-- restores the newest copies beside the real ones, and we look whether what
-- comes back is whole. Twenty-four rows a year, which name no company.
--
-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint
-- `alerts` has a handful of rows, in a table that only this list limits.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

CREATE TABLE restore_checks (
    id varchar(26) PRIMARY KEY,
    of_what text NOT NULL CHECK (of_what IN ('database', 'files')),
    -- AWS's own number for the restore, so that one is counted once whichever
    -- server looks at it; none for a copy we looked at by hand.
    job text UNIQUE CHECK (job <> ''),
    whole boolean NOT NULL,
    checked_at timestamptz NOT NULL
);
CREATE INDEX restore_checks_by_time ON restore_checks (of_what, checked_at DESC);
GRANT SELECT, INSERT ON restore_checks TO recordant_app;

ALTER TABLE alerts DROP CONSTRAINT alerts_kind_check;
ALTER TABLE alerts ADD CONSTRAINT alerts_kind_check
    CHECK (kind IN ('files_wait', 'scanner_silent', 'signatures_old', 'file_changed', 'checks_late',
                    'log_changed', 'log_unchecked', 'log_not_stamped', 'security_log_waits', 'deletion_waits',
                    'company_overdue', 'mail_waits', 'queue_waits', 'job_failed', 'disk_full', 'clock_off',
                    'emergency_access', 'restore_failed', 'restore_late'));
