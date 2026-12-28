-- The rows from before 0081 keep its rule too (W14.9, D-227). In a migration
-- of its own, so that people go on working while the table is read.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

ALTER TABLE original_files VALIDATE CONSTRAINT original_files_only_signed_pdfs_have_a_signature_state;
