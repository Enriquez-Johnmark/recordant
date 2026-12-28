-- The checks of 0088, of the rows that were there already.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '5min';

ALTER TABLE upload_attachments VALIDATE CONSTRAINT upload_attachments_request;
ALTER TABLE notifications VALIDATE CONSTRAINT notifications_request;
ALTER TABLE notifications VALIDATE CONSTRAINT notifications_kind_is_known;
ALTER TABLE notifications VALIDATE CONSTRAINT notifications_name_the_day;
ALTER TABLE notifications VALIDATE CONSTRAINT notifications_name_what_it_is_about;
