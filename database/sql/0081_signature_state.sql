-- Whether a signed PDF is as it was signed (W14.9, D-227). The worker looks
-- once, when the file arrives. An Original file never changes, so neither
-- does the answer.
--
-- intact: as it was when it was last signed. added_to: what was signed is as
-- it was, and something was added after the last signature. changed: it was
-- changed after it was signed. unclear: nobody could tell. Empty: a signed PDF
-- from before this, and every file that is not one.
--
-- The rows that are there are looked at in 0082, when nobody waits for it.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '60s';

ALTER TABLE original_files
    ADD COLUMN signature_state text,
    ADD CONSTRAINT original_files_only_signed_pdfs_have_a_signature_state
        CHECK (signature_state IS NULL
               OR (digitally_signed IS TRUE AND signature_state IN ('intact', 'added_to', 'changed', 'unclear'))) NOT VALID;
