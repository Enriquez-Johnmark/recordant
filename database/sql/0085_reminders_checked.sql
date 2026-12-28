-- The checks of 0084, of the notifications that were there already.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '5min';

ALTER TABLE notifications VALIDATE CONSTRAINT notifications_kind_is_known;
ALTER TABLE notifications VALIDATE CONSTRAINT notifications_name_the_version;
ALTER TABLE notifications VALIDATE CONSTRAINT notifications_name_the_day;
