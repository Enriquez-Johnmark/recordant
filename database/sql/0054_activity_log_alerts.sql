-- What we are told of too: an Activity log that is not as it was written, and
-- one that could not be checked (W5.2, D-197).
SET LOCAL lock_timeout = '5s';

ALTER TABLE alerts DROP CONSTRAINT alerts_kind_check;
ALTER TABLE alerts ADD CONSTRAINT alerts_kind_check
    CHECK (kind IN ('files_wait', 'scanner_silent', 'signatures_old', 'file_changed', 'checks_late',
                    'log_changed', 'log_unchecked'));
