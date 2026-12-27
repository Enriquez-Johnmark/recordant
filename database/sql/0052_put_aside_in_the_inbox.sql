-- An Inbox item that somebody took out of the Inbox without filing it (W3.8,
-- D-194): the same file was in Recordant already. Its rows and file stay as
-- they are, and nobody sees it any more.
--
-- squawk-ignore-file constraint-missing-not-valid, adding-foreign-key-constraint
-- These read the table once while they are added. No client uses the app yet.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

ALTER TABLE documents
    ADD COLUMN put_aside_at timestamptz,
    ADD COLUMN put_aside_by bigint REFERENCES users (id),
    ADD COLUMN put_aside_for text CHECK (put_aside_for IN ('same_file')),
    ADD CONSTRAINT documents_put_aside_by_someone_for_a_reason
        CHECK (num_nonnulls(put_aside_at, put_aside_by, put_aside_for) IN (0, 3)),
    -- What was filed goes to Trash.
    ADD CONSTRAINT documents_put_aside_before_filing
        CHECK (put_aside_at IS NULL OR status = 'inbox');
