-- W11.6, D-226: an independent authority puts a time-stamp on each digest of
-- an Activity log, and once a week a company's admins get the fingerprint by
-- email. The digests and their time-stamps are kept outside the database.
--
-- squawk-ignore-file adding-field-with-default, constraint-missing-not-valid, ban-drop-constraint
-- A fixed default writes no row anew. The table of alerts holds a few rows.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- 1. Whether the company's admins get that email.
ALTER TABLE companies ADD COLUMN fingerprint_emails boolean NOT NULL DEFAULT true;
GRANT UPDATE (fingerprint_emails) ON companies TO recordant_app;
DROP TRIGGER companies_read_only_while_leaving ON companies;
CREATE TRIGGER companies_read_only_while_leaving
    BEFORE UPDATE OF idle_minutes, fingerprint_emails, project_word, project_words ON companies
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- 2. We are told when the authority gives none.
ALTER TABLE alerts DROP CONSTRAINT alerts_kind_check;
ALTER TABLE alerts ADD CONSTRAINT alerts_kind_check
    CHECK (kind IN ('files_wait', 'scanner_silent', 'signatures_old', 'file_changed', 'checks_late',
                    'log_changed', 'log_unchecked', 'log_not_stamped', 'security_log_waits', 'deletion_waits',
                    'company_overdue', 'mail_waits', 'queue_waits', 'job_failed', 'disk_full', 'clock_off'));
