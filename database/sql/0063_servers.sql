-- How our two servers are, and alerts that last (W7.6, D-208): each server
-- writes down every few minutes how full its disk is and how far its clock is
-- from the database's. No company is named here.
--
-- squawk-ignore-file constraint-missing-not-valid, ban-drop-constraint
-- A handful of rows, in a table that only this list limits.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

CREATE TABLE server_reports (
    server text PRIMARY KEY CHECK (server IN ('web', 'worker')),
    -- Of the space the app may use, in percent.
    disk_used bigint NOT NULL CHECK (disk_used BETWEEN 0 AND 100),
    -- In milliseconds, whichever way it is off.
    clock_off bigint NOT NULL CHECK (clock_off >= 0),
    reported_at timestamptz NOT NULL
);
GRANT SELECT, INSERT, UPDATE (disk_used, clock_off, reported_at) ON server_reports TO recordant_app, recordant_worker;

-- An alert that lasts is told again every day.
ALTER TABLE alerts ADD COLUMN told_at timestamptz NOT NULL DEFAULT now();
GRANT UPDATE (told_at) ON alerts TO recordant_app;

ALTER TABLE alerts DROP CONSTRAINT alerts_kind_check;
ALTER TABLE alerts ADD CONSTRAINT alerts_kind_check
    CHECK (kind IN ('files_wait', 'scanner_silent', 'signatures_old', 'file_changed', 'checks_late',
                    'log_changed', 'log_unchecked', 'security_log_waits', 'deletion_waits', 'company_overdue',
                    'mail_waits', 'queue_waits', 'job_failed', 'disk_full', 'clock_off'));
