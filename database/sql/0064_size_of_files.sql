-- What a company's files take (W7.2, D-207), counted from this index alone:
-- without it the Usage page and the console read every row there is of them.
-- squawk-ignore-file require-concurrent-index-creation
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

CREATE INDEX original_files_by_size ON original_files (company_id, storage_key) INCLUDE (size_bytes);
