-- The web app tells people which pages were hard to read (W9.4, D-211). It
-- may know of a page that it is there, how it was read and how sure the
-- reader was; what it says stays with search (0060) and the worker.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

ALTER POLICY company_isolation ON page_texts TO recordant_app, recordant_purge, recordant_worker;
GRANT SELECT (company_id, version_id, page, read_from, sure) ON page_texts TO recordant_app;
