-- The check of 0104, of the rows that were there already.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '5min';

ALTER TABLE activity_log VALIDATE CONSTRAINT activity_log_only_access_records_where_from;
