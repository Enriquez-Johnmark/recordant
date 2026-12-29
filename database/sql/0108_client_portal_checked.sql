-- The checks of 0106, of the rows that were there already.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '5min';

ALTER TABLE document_requests VALIDATE CONSTRAINT document_requests_asked_outside;
ALTER TABLE document_requests VALIDATE CONSTRAINT document_requests_are_of_one;
ALTER TABLE uploads VALIDATE CONSTRAINT uploads_channel_check;
ALTER TABLE versions VALIDATE CONSTRAINT versions_channel_check;
